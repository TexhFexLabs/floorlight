//! Full in-browser demo hub (`demo-site` feature): runs the sans-io [`DemoSource`],
//! 24 h sensor history, live sun, alerts, dashboards, built-in theme switching and an
//! in-RAM house editor entirely inside WebAssembly with zero network traffic.
//!
//! Refreshing the browser tab discards all RAM state and returns cleanly to the default
//! demo house and device states.

use floorlight_core::EntityCache;
use floorlight_core::ServerEnd;
use floorlight_core::alerts::{AlertBindings, AlertConfig, AlertTile, AlertWatch, Alerts};
use floorlight_core::history::HistoryStore;
use floorlight_core::sun::{DAY_ELEVATION_DEG, Location, solar_position};
use floorlight_house::House;
use floorlight_protocol::dash::{Dashboards, Metric};
use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};
use floorlight_protocol::{
    AlertThresholds, ClientMsg, ConnectionState, EntityDiff, EntityRef, HubSettings, ListSource,
    Notice, PROTOCOL_VERSION, Role, SaveOutcome, ServerMsg, SourceId, SunState,
};
use floorlight_sources::demo::{DemoSource, LOCATION, QUICK};

/// The full two-storey showcase house with outdoor terrace, double patio doors, climate
/// sensors, media players, lamps and homelab rack.
pub const DEMO_HOUSE_RON: &str = include_str!("../../app/assets/demo.house.ron");

/// Fixed seed so the demo starts deterministically.
pub const DEMO_SEED: u64 = 0x00F1_0071;

const DEFAULT_DARK_THEME: &str = "Obsidian";
const DEFAULT_LIGHT_THEME: &str = "Papier";

/// In-browser demo core answering the shell's [`ClientMsg`]s purely from RAM.
pub struct DemoCore {
    source: DemoSource,
    cache: EntityCache,
    alerts: Alerts,
    bindings: AlertBindings,
    history: HistoryStore,
    house_ron: String,
    house_rev: u64,
    dashboards: Dashboards,
    hub_settings: HubSettings,
    palettes: Vec<ThemePalette>,
    last_sun: Option<SunState>,
}

fn demo_quick_refs() -> Vec<EntityRef> {
    QUICK
        .iter()
        .map(|id| EntityRef::new(SourceId(0), id))
        .collect()
}

fn demo_sun(unix_ms: u64) -> Option<SunState> {
    let loc = Location {
        latitude: LOCATION.0,
        longitude: LOCATION.1,
        elevation_m: LOCATION.2,
    };
    let (az, el) = solar_position(&loc, unix_ms)?;
    Some(SunState {
        azimuth_deg: az as f32,
        elevation_deg: el as f32,
        day: el >= DAY_ELEVATION_DEG,
    })
}

fn build_alert_bindings(house: &House, dash: &Dashboards) -> AlertBindings {
    let mut b = AlertBindings::default();
    let push = |b: &mut AlertBindings, w: AlertWatch| {
        if !b.watched.iter().any(|x| x.entity == w.entity) {
            b.watched.push(w);
        }
    };
    for f in &house.floors {
        for w in &f.walls {
            for o in &w.openings {
                for c in o.contact.iter().chain(o.contact_right.iter()) {
                    push(
                        &mut b,
                        AlertWatch {
                            entity: c.to_ref(),
                            object: Some(o.id.0.clone()),
                            opening: true,
                        },
                    );
                }
            }
        }
        for o in &f.objects {
            let object: Box<str> = o.id.0.clone();
            if let Some(e) = &o.entity {
                push(
                    &mut b,
                    AlertWatch {
                        entity: e.to_ref(),
                        object: Some(object.clone()),
                        opening: false,
                    },
                );
            }
            for e in o.station.iter().flat_map(|s| &s.shown) {
                push(
                    &mut b,
                    AlertWatch {
                        entity: e.to_ref(),
                        object: Some(object.clone()),
                        opening: false,
                    },
                );
            }
        }
    }
    for s in &dash.servers {
        for t in &s.tiles {
            if t.metric == Metric::Services {
                for e in &t.entities {
                    b.tiles.push(AlertTile {
                        entity: e.clone(),
                        server: s.id.clone(),
                        warn: None,
                        crit: None,
                        service: true,
                    });
                }
                continue;
            }
            let Some(e) = t.entities.first() else {
                continue;
            };
            if t.warn.is_none() && t.crit.is_none() {
                continue;
            }
            b.tiles.push(AlertTile {
                entity: e.clone(),
                server: s.id.clone(),
                warn: t.warn,
                crit: t.crit,
                service: false,
            });
        }
    }
    b
}

fn alert_config(t: AlertThresholds) -> AlertConfig {
    AlertConfig {
        open_min: t.open_min,
        unavailable_min: t.unavailable_min,
        battery_pct: t.battery_pct as f32,
    }
}

impl DemoCore {
    pub fn new(house: &House, palettes: Vec<ThemePalette>, now_unix_ms: u64) -> Self {
        let now_s = now_unix_ms as f64 / 1000.0;
        let source = DemoSource::new(DEMO_SEED, now_s);
        let dashboards = floorlight_sources::demo::dashboards();

        let mut cache = EntityCache::new();
        let initial_diffs = source.snapshot();
        for d in &initial_diffs {
            cache.apply(d);
        }

        // Pre-populate 24 h of history for every numeric sensor so charts render at once.
        let mut history = HistoryStore::new();
        history.set_now(now_s);
        let sensor_ids: Vec<EntityRef> = initial_diffs
            .iter()
            .filter_map(|d| match d {
                EntityDiff::Add { id, state } if state.state.parse::<f32>().is_ok() => {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        let end = now_s as i64;
        for (id, points) in source.backfill(&sensor_ids, end - 86_400, end) {
            if let Ok(series) = history.bind(&id) {
                history.backfill(series, &points);
            }
        }

        let thresholds = AlertThresholds::default();
        let bindings = build_alert_bindings(house, &dashboards);
        let mut alerts = Alerts::new(alert_config(thresholds));
        alerts.evaluate(&cache, &bindings, now_unix_ms);

        let hub_settings = HubSettings {
            ha_url: None,
            theme: Some("dark".into()),
            theme_dark: Some(DEFAULT_DARK_THEME.into()),
            theme_light: Some(DEFAULT_LIGHT_THEME.into()),
            port: 7420,
            web: true,
            has_token: false,
            credentials_allowed: false,
            house: Some("demo".into()),
            houses: vec!["demo".into()],
            alerts: thresholds,
            quick: demo_quick_refs(),
            // Hide HA URL/token login controls in the browser demo while keeping theme
            // selection and quick-access settings working live in RAM.
            addon: true,
            tts_engine: None,
            tts_language: None,
            tts_voices: floorlight_sources::demo::tts_voices(),
        };

        Self {
            source,
            cache,
            alerts,
            bindings,
            history,
            house_ron: DEMO_HOUSE_RON.to_owned(),
            house_rev: 1,
            dashboards,
            hub_settings,
            palettes,
            last_sun: demo_sun(now_unix_ms),
        }
    }

    /// Answers every queued client message.
    pub fn pump(&mut self, server: &ServerEnd, now_unix_ms: u64) {
        while let Some(msg) = server.try_recv() {
            for reply in self.answer(msg, now_unix_ms) {
                if let Err(e) = server.send(reply) {
                    tracing::warn!(error = %e, "demo reply dropped");
                }
            }
        }
    }

    /// Periodic live tick: advances simulated sensors, history, alerts and sun.
    pub fn tick(&mut self, server: &ServerEnd, now_unix_ms: u64) {
        let now_s = now_unix_ms as f64 / 1000.0;
        let diffs = self.source.tick(now_unix_ms);
        let mut out = Vec::new();
        if !diffs.is_empty() {
            self.history.set_now(now_s);
            for d in &diffs {
                self.cache.apply(d);
                if let EntityDiff::Add { id, state } = d
                    && let Ok(v) = state.state.parse::<f32>()
                    && let Some(series) = self.history.series(id)
                {
                    self.history.record(series, now_s, v);
                }
            }
            out.push(ServerMsg::EntityDelta(diffs));
        }
        if self
            .alerts
            .evaluate(&self.cache, &self.bindings, now_unix_ms)
        {
            out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
        }
        let sun = demo_sun(now_unix_ms);
        if sun != self.last_sun {
            self.last_sun = sun;
            out.push(ServerMsg::Sun(sun));
        }
        for msg in out {
            if let Err(e) = server.send(msg) {
                tracing::warn!(error = %e, "demo tick dropped");
            }
        }
    }

    fn theme_spec(&self) -> Option<ThemeSpec> {
        if self.palettes.is_empty() {
            return None;
        }
        let default_mode = match self.hub_settings.theme.as_deref() {
            Some("light") => ThemeMode::Light,
            Some("auto") => ThemeMode::Auto,
            _ => ThemeMode::Dark,
        };
        let mut spec = ThemeSpec {
            palettes: self.palettes.clone(),
            default_mode,
            default_dark: "".into(),
            default_light: "".into(),
        };
        // the admin defaults name existing themes (the same fallback as on a device)
        let name = |spec: &ThemeSpec, wanted: Option<&str>, dark: bool| -> Box<str> {
            spec.pick(wanted, dark)
                .map(|p| p.name.clone())
                .unwrap_or_default()
        };
        spec.default_dark = name(&spec, self.hub_settings.theme_dark.as_deref(), true);
        spec.default_light = name(&spec, self.hub_settings.theme_light.as_deref(), false);
        Some(spec)
    }

    fn snapshot_msg(&self) -> ServerMsg {
        let entities = self
            .source
            .snapshot()
            .into_iter()
            .filter_map(|d| match d {
                EntityDiff::Add { id, state } => Some((id, state)),
                _ => None,
            })
            .collect();
        ServerMsg::Snapshot { entities }
    }

    fn answer(&mut self, msg: ClientMsg, now_unix_ms: u64) -> Vec<ServerMsg> {
        let now_s = now_unix_ms as f64 / 1000.0;
        match msg {
            ClientMsg::Hello { .. } => {
                let mut out = vec![
                    ServerMsg::Hello {
                        version: PROTOCOL_VERSION,
                        error: None,
                    },
                    ServerMsg::Welcome {
                        role: Role::Admin,
                        house_rev: self.house_rev,
                        device: None,
                    },
                    ServerMsg::ConnectionState(ConnectionState::Connected),
                    ServerMsg::Sun(self.last_sun),
                    ServerMsg::Dashboards(self.dashboards.clone()),
                    ServerMsg::QuickList(self.hub_settings.quick.clone()),
                    ServerMsg::HubSettings(self.hub_settings.clone()),
                    self.snapshot_msg(),
                    ServerMsg::Alerts(self.alerts.list().to_vec()),
                ];
                if let Some(spec) = self.theme_spec() {
                    out.push(ServerMsg::Theme(Box::new(spec)));
                }
                out
            }
            ClientMsg::Command { id, cmd } => {
                let (outcome, diffs) = self.source.command(&cmd, now_s);
                let mut out = vec![ServerMsg::CommandResult { id, outcome }];
                if !diffs.is_empty() {
                    for d in &diffs {
                        self.cache.apply(d);
                    }
                    out.push(ServerMsg::EntityDelta(diffs));
                    if self
                        .alerts
                        .evaluate(&self.cache, &self.bindings, now_unix_ms)
                    {
                        out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
                    }
                }
                out
            }
            ClientMsg::GetHouse => vec![ServerMsg::House {
                rev: self.house_rev,
                doc: self.house_ron.clone().into(),
            }],
            ClientMsg::SaveHouse { base_revision, doc } => {
                if base_revision != self.house_rev {
                    return vec![ServerMsg::SaveResult {
                        base_revision,
                        outcome: SaveOutcome::Conflict {
                            current: self.house_rev,
                        },
                    }];
                }
                let house = match floorlight_house::from_ron_str(&doc) {
                    Ok(h) => h,
                    Err(e) => {
                        return vec![ServerMsg::SaveResult {
                            base_revision,
                            outcome: SaveOutcome::Failed {
                                message: e.to_string().into(),
                            },
                        }];
                    }
                };
                if let Err(e) = floorlight_house::build_geometry(&house) {
                    return vec![ServerMsg::SaveResult {
                        base_revision,
                        outcome: SaveOutcome::Failed {
                            message: e.to_string().into(),
                        },
                    }];
                }
                self.house_rev += 1;
                self.house_ron = doc.into_string();
                self.bindings = build_alert_bindings(&house, &self.dashboards);
                let mut out = vec![
                    ServerMsg::SaveResult {
                        base_revision,
                        outcome: SaveOutcome::Saved {
                            rev: self.house_rev,
                        },
                    },
                    ServerMsg::House {
                        rev: self.house_rev,
                        doc: self.house_ron.clone().into(),
                    },
                ];
                if self
                    .alerts
                    .evaluate(&self.cache, &self.bindings, now_unix_ms)
                {
                    out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
                }
                out
            }
            ClientMsg::ListEntities { req } => vec![ServerMsg::EntityList {
                req,
                source: ListSource::Registry,
                entities: self.source.entity_list(),
            }],
            ClientMsg::GetHistory { entities } => {
                let series = entities
                    .iter()
                    .filter_map(|e| self.history.series(e).map(|s| self.history.export(s)))
                    .collect();
                vec![ServerMsg::History(series)]
            }
            ClientMsg::GetHubSettings => vec![ServerMsg::HubSettings(self.hub_settings.clone())],
            ClientMsg::SetHubSettings(mut next) => {
                next.addon = true;
                next.credentials_allowed = false;
                next.has_token = false;
                next.ha_url = None;
                next.house = self.hub_settings.house.clone();
                next.houses = self.hub_settings.houses.clone();
                if !next.alerts.is_valid() {
                    next.alerts = self.hub_settings.alerts;
                }
                self.alerts.set_config(alert_config(next.alerts));
                self.hub_settings = next;
                let mut out = vec![
                    ServerMsg::HubSettings(self.hub_settings.clone()),
                    ServerMsg::QuickList(self.hub_settings.quick.clone()),
                ];
                if let Some(spec) = self.theme_spec() {
                    out.push(ServerMsg::Theme(Box::new(spec)));
                }
                if self
                    .alerts
                    .evaluate(&self.cache, &self.bindings, now_unix_ms)
                {
                    out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
                }
                out
            }
            ClientMsg::SetDashboards(dash) => {
                self.dashboards = dash.clone();
                if let Ok(house) = floorlight_house::from_ron_str(&self.house_ron) {
                    self.bindings = build_alert_bindings(&house, &self.dashboards);
                }
                vec![ServerMsg::Dashboards(dash)]
            }
            ClientMsg::ListDevices => vec![ServerMsg::Devices(Vec::new())],
            ClientMsg::ListBackups => vec![ServerMsg::Backups(Vec::new())],
            ClientMsg::SetHaCredentials { .. } => vec![ServerMsg::CredentialsResult {
                ok: false,
                error: Some("demo-cannot-save".into()),
            }],
            ClientMsg::ImportTheme { .. } => vec![ServerMsg::ThemeImported {
                ok: false,
                error: Some(Notice::new("demo-cannot-save")),
            }],
            ClientMsg::RestoreBackup { .. } => {
                vec![ServerMsg::RestoreFailed(Notice::new("demo-cannot-save"))]
            }
            // the browser demo keeps no files: no plan underlays (1.3)
            ClientMsg::PutAsset { req, .. } => vec![ServerMsg::AssetStored {
                req,
                result: Err(floorlight_protocol::Notice::new("asset-demo")),
            }],
            ClientMsg::GetAsset { id } => vec![ServerMsg::Asset {
                id,
                px: (0, 0),
                luma: Vec::new(),
            }],
            ClientMsg::GetCameraSnapshot { entity } => {
                // the demo camera (1.3): a synthetic picture, every camera alike
                let (size, rgb) = if entity.domain() == "camera" {
                    floorlight_sources::demo::camera_picture(now_unix_ms)
                } else {
                    ((0, 0), Vec::new())
                };
                vec![ServerMsg::CameraSnapshot {
                    entity,
                    size,
                    rgb,
                    taken_ms: now_unix_ms,
                }]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_core::{Waker, in_proc_pair};
    use floorlight_protocol::{Command, CommandId, CommandOutcome};

    use super::*;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    const NOW_MS: u64 = 1_795_953_600_000;

    fn test_palettes() -> Vec<ThemePalette> {
        let pal = |name: &str, dark: bool| ThemePalette {
            name: name.into(),
            dark,
            ..Default::default()
        };
        vec![
            pal("Obsidian", true),
            pal("Papier", false),
            pal("Ember", true),
        ]
    }

    #[test]
    fn handshake_sends_snapshot_theme_dashboards_and_alerts() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 32);
        let house = floorlight_house::from_ron_str(DEMO_HOUSE_RON).unwrap();
        let mut core = DemoCore::new(&house, test_palettes(), NOW_MS);
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .unwrap();
        core.pump(&server, NOW_MS);
        let msgs: Vec<_> = std::iter::from_fn(|| client.try_recv()).collect();
        assert!(msgs.iter().any(|m| matches!(
            m,
            ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 1,
                ..
            }
        )));
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMsg::Dashboards(d) if d.servers.len() == 3))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMsg::QuickList(q) if !q.is_empty()))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMsg::Theme(t) if &*t.default_dark == "Obsidian"))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMsg::Snapshot { entities } if entities.len() > 30))
        );
        assert!(msgs.iter().any(|m| matches!(m, ServerMsg::Sun(Some(_)))));
    }

    #[test]
    fn editor_saves_in_ram_and_rejects_bad_ron_or_stale_rev() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 32);
        let house = floorlight_house::from_ron_str(DEMO_HOUSE_RON).unwrap();
        let mut core = DemoCore::new(&house, test_palettes(), NOW_MS);

        // Stale revision -> conflict
        client
            .send(ClientMsg::SaveHouse {
                base_revision: 99,
                doc: DEMO_HOUSE_RON.into(),
            })
            .unwrap();
        core.pump(&server, NOW_MS);
        assert!(matches!(
            client.try_recv(),
            Some(ServerMsg::SaveResult {
                outcome: SaveOutcome::Conflict { current: 1 },
                ..
            })
        ));

        // Invalid RON -> failed
        client
            .send(ClientMsg::SaveHouse {
                base_revision: 1,
                doc: "not valid ron".into(),
            })
            .unwrap();
        core.pump(&server, NOW_MS);
        assert!(matches!(
            client.try_recv(),
            Some(ServerMsg::SaveResult {
                outcome: SaveOutcome::Failed { .. },
                ..
            })
        ));

        // Valid edit -> saved in RAM as rev 2 and broadcast back
        let edited = DEMO_HOUSE_RON.replace("Unser Zuhause", "Demo Edit");
        client
            .send(ClientMsg::SaveHouse {
                base_revision: 1,
                doc: edited.into(),
            })
            .unwrap();
        core.pump(&server, NOW_MS);
        assert!(matches!(
            client.try_recv(),
            Some(ServerMsg::SaveResult {
                outcome: SaveOutcome::Saved { rev: 2 },
                ..
            })
        ));
        assert!(matches!(
            client.try_recv(),
            Some(ServerMsg::House { rev: 2, doc }) if doc.contains("Demo Edit")
        ));
    }

    #[test]
    fn commands_history_and_theme_switch_work_in_ram() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 32);
        let house = floorlight_house::from_ron_str(DEMO_HOUSE_RON).unwrap();
        let mut core = DemoCore::new(&house, test_palettes(), NOW_MS);

        // Toggle a light
        client
            .send(ClientMsg::Command {
                id: CommandId(1),
                cmd: Command::CallService {
                    domain: "light".into(),
                    service: "turn_on".into(),
                    target: EntityRef::new(SourceId(0), "light.kueche_spots"),
                    data: vec![],
                    optimistic: None,
                },
            })
            .unwrap();
        core.pump(&server, NOW_MS + 1_000);
        let msgs: Vec<_> = std::iter::from_fn(|| client.try_recv()).collect();
        assert!(msgs.iter().any(|m| matches!(
            m,
            ServerMsg::CommandResult {
                id: CommandId(1),
                outcome: CommandOutcome::Ok
            }
        )));
        assert!(msgs.iter().any(|m| matches!(m, ServerMsg::EntityDelta(_))));

        // History is pre-filled for 24 h
        let cpu = EntityRef::new(SourceId(0), "sensor.homelab_cpu");
        client
            .send(ClientMsg::GetHistory {
                entities: vec![cpu.clone()],
            })
            .unwrap();
        core.pump(&server, NOW_MS + 2_000);
        let Some(ServerMsg::History(series)) = client.try_recv() else {
            panic!("expected history");
        };
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].id, cpu);

        // Switch theme to Ember
        let mut next = core.hub_settings.clone();
        next.theme_dark = Some("Ember".into());
        client.send(ClientMsg::SetHubSettings(next)).unwrap();
        core.pump(&server, NOW_MS + 3_000);
        let msgs: Vec<_> = std::iter::from_fn(|| client.try_recv()).collect();
        assert!(
            msgs.iter()
                .any(|m| matches!(m, ServerMsg::Theme(t) if &*t.default_dark == "Ember"))
        );
    }
}
