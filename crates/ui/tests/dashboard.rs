//! Server dashboard page tests (P4.4.3): auto tile mapping, thresholds & non-numeric
//! states, services up/down counts, sparkline rebuild caching, swipe & tab bar switching,
//! single `GetHistory` on open, and idle `next_wake_ms() == None`.

use std::sync::Arc;

use floorlight_core::history::HistoryStore;
use floorlight_core::{IN_PROC_CAPACITY, Replica, Waker, in_proc_pair};
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{
    AttrValue, ClientMsg, ConnectionState, EntityDiff, EntityInfo, EntityRef, EntityState,
    ServerMsg, SourceId,
};
use floorlight_render::OrbitCamera;
use floorlight_ui::app::host::Host;
use floorlight_ui::app::shell::{Scene, Shell, UiState};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::dashboard::chart::SparkCache;
use floorlight_ui::dashboard::metrics::auto_tiles;
use floorlight_ui::dashboard::tiles::{
    TileLevel, format_tile_value, format_uptime, grid_columns, parse_iso8601_unix_s,
    service_counts, tile_level,
};
use floorlight_ui::dashboard::{DashboardPage, Page};
use floorlight_ui::{I18n, PointerButton, PointerEvent};
use glam::Vec2;

fn eref(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn info(id: &str, name: &str) -> EntityInfo {
    EntityInfo {
        id: eref(id),
        name: name.into(),
        device: Some("ZimaBoard".into()),
        device_id: Some("dev-zima".into()),
        platform: None,
        category: None,
        hidden: false,
        area: None,
    }
}

fn state(s: &str, unit: Option<&str>) -> EntityState {
    let attributes = match unit {
        Some(u) => vec![("unit_of_measurement".into(), AttrValue::Str(u.into()))],
        None => vec![],
    };
    EntityState {
        state: s.into(),
        attributes,
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn replica_with(entries: &[(&str, &str, Option<&str>)]) -> Replica {
    let mut r = Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: entries
                .iter()
                .map(|(id, s, u)| (eref(id), state(s, *u)))
                .collect(),
        },
        0,
    );
    r
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

#[derive(Default)]
struct FakeHost {
    redraws: u32,
    /// Raw egui events for the next pass (P8.6.2 tests).
    events: Vec<egui::Event>,
    /// The screen size egui sees; `None` keeps egui's default.
    size: Option<(f32, f32)>,
}

impl Host for FakeHost {
    fn request_redraw(&mut self) {
        self.redraws += 1;
    }
    fn pre_present(&mut self) {}
    fn recreate_surface(&mut self, _: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        None
    }
    fn egui_input(&mut self) -> egui::RawInput {
        egui::RawInput {
            screen_rect: self
                .size
                .map(|(w, h)| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        }
    }
    fn egui_output(&mut self, _: egui::PlatformOutput) {}
    fn save_conflict(&mut self, _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn unix_ms(&self) -> u64 {
        0
    }
}

fn two_server_dashboards() -> Dashboards {
    Dashboards {
        servers: vec![
            ServerDash {
                id: "zima".into(),
                name: "ZimaBoard".into(),
                tiles: vec![
                    Tile::new(Metric::CpuPercent, vec![eref("sensor.zima_processor_use")]),
                    Tile::new(
                        Metric::RamPercent,
                        vec![eref("sensor.zima_memory_use_percent")],
                    ),
                ],
            },
            ServerDash {
                id: "nas".into(),
                name: "NAS".into(),
                tiles: vec![Tile::new(
                    Metric::CpuPercent,
                    vec![eref("sensor.nas_processor_use")],
                )],
            },
        ],
    }
}

fn headless_shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    let house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    let geometry = floorlight_house::build_geometry(&house).unwrap();
    let app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    let mut shell = Shell::new(
        app,
        client,
        Scene {
            house,
            geometry,
            rev: 1,
        },
        UiState::new(I18n::new("en")),
    );
    assert!(matches!(server.try_recv(), Some(ClientMsg::Hello { .. })));
    shell.set_window((800, 480), 1.0);
    let mut host = FakeHost::default();
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Dashboards(two_server_dashboards()))
        .unwrap();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![
                (eref("sensor.zima_processor_use"), state("42", Some("%"))),
                (
                    eref("sensor.zima_memory_use_percent"),
                    state("60", Some("%")),
                ),
                (eref("sensor.nas_processor_use"), state("15", Some("%"))),
            ],
        })
        .unwrap();
    shell.wake(0, &mut host);
    (shell, server, host)
}

#[test]
fn auto_tiles_map_system_monitor() {
    let entities = vec![
        info("sensor.zima_processor_use", "Processor use"),
        info("sensor.zima_load_1m", "Load (1m)"),
        info("sensor.zima_load_5m", "Load (5m)"),
        info("sensor.zima_processor_temperature", "Processor temperature"),
        info("sensor.zima_memory_use_percent", "Memory use (percent)"),
        info("sensor.zima_disk_use_percent", "Disk use (percent) /"),
        info(
            "sensor.zima_disk_use_percent_data",
            "Disk use (percent) /data",
        ),
        info("sensor.zima_network_in_eth0", "Network in eth0"),
        info("sensor.zima_network_out_eth0", "Network out eth0"),
        info("sensor.zima_last_boot", "Last boot"),
        info("binary_sensor.zima_docker_caddy", "Caddy"),
        info("sensor.zima_container_postgres_state", "Postgres state"),
    ];
    let tiles = auto_tiles(&entities);
    let metrics: Vec<Metric> = tiles.iter().map(|t| t.metric).collect();
    assert_eq!(
        metrics,
        vec![
            Metric::CpuPercent,
            Metric::Load,
            Metric::Temperature,
            Metric::RamPercent,
            Metric::Disk,
            Metric::Disk,
            Metric::NetRx,
            Metric::NetTx,
            Metric::Uptime,
            Metric::Services,
        ]
    );
    assert_eq!(tiles[1].entities, vec![eref("sensor.zima_load_1m")]);
    assert_eq!(tiles[4].label.as_deref(), Some("Disk /"));
    assert_eq!(tiles[5].label.as_deref(), Some("Disk /data"));
    assert_eq!(tiles[9].entities.len(), 2);
}

/// P8.6.1: the Glances source's entity names map to the same tiles.
#[test]
fn auto_tiles_map_glances() {
    let entities = vec![
        info("sensor.zima_cpu", "zima CPU"),
        info("sensor.zima_load_1m", "zima load"),
        info("sensor.zima_cpu_temp", "zima CPU temperature"),
        info("sensor.zima_mem", "zima memory"),
        info("sensor.zima_fs_root", "zima /"),
        info("sensor.zima_fs_mnt_user", "zima /mnt/user"),
        info("sensor.zima_network_in_enp2s0", "zima network in (enp2s0)"),
        info(
            "sensor.zima_network_out_enp2s0",
            "zima network out (enp2s0)",
        ),
        info("sensor.zima_uptime", "zima uptime"),
        info("sensor.zima_system", "zima system"),
        info("binary_sensor.zima_homeassistant", "homeassistant"),
    ];
    let tiles = auto_tiles(&entities);
    let metrics: Vec<Metric> = tiles.iter().map(|t| t.metric).collect();
    assert_eq!(
        metrics,
        vec![
            Metric::CpuPercent,
            Metric::Load,
            Metric::Temperature,
            Metric::RamPercent,
            Metric::Disk,
            Metric::Disk,
            Metric::NetRx,
            Metric::NetTx,
            Metric::Uptime,
            Metric::Services,
        ]
    );
    assert_eq!(tiles[0].entities, vec![eref("sensor.zima_cpu")]);
    assert_eq!(tiles[4].label.as_deref(), Some("Disk /"));
    assert_eq!(tiles[5].label.as_deref(), Some("Disk /mnt/user"));
}

#[test]
fn thresholds_colour_tiles() {
    let tile = Tile::new(Metric::CpuPercent, vec![eref("sensor.cpu")]);
    let mut buf = String::new();

    let r50 = replica_with(&[("sensor.cpu", "50", Some("%"))]);
    assert_eq!(tile_level(&tile, &r50), TileLevel::Normal);
    format_tile_value(&mut buf, &tile, &r50, "en", None);
    assert_eq!(buf, "50 %");

    let r85 = replica_with(&[("sensor.cpu", "85", Some("%"))]);
    assert_eq!(tile_level(&tile, &r85), TileLevel::Warn);

    let r97 = replica_with(&[("sensor.cpu", "97", Some("%"))]);
    assert_eq!(tile_level(&tile, &r97), TileLevel::Crit);

    // review focus 5: unavailable never fires a threshold and formats as "–"
    let runavail = replica_with(&[("sensor.cpu", "unavailable", Some("%"))]);
    assert_eq!(tile_level(&tile, &runavail), TileLevel::Normal);
    format_tile_value(&mut buf, &tile, &runavail, "en", None);
    assert_eq!(buf, "–");

    // uptime formatting: 3 d 4 h
    let boot_s = parse_iso8601_unix_s("2026-11-26T08:00:00+00:00").unwrap();
    let now_s = parse_iso8601_unix_s("2026-11-29T12:00:00+00:00").unwrap();
    format_uptime(&mut buf, now_s - boot_s);
    assert_eq!(buf, "3 d 4 h");

    // responsive grid: 2 columns at 800 px, min 180 px
    assert_eq!(grid_columns(768.0), 2);
    assert_eq!(grid_columns(350.0), 1);
}

#[test]
fn services_tile_counts_up_and_down() {
    let tile = Tile::new(
        Metric::Services,
        vec![
            eref("binary_sensor.caddy"),
            eref("sensor.container_db_state"),
            eref("binary_sensor.backup"),
        ],
    );
    let mut buf = String::new();

    let all_up = replica_with(&[
        ("binary_sensor.caddy", "on", None),
        ("sensor.container_db_state", "running", None),
        ("binary_sensor.backup", "on", None),
    ]);
    assert_eq!(service_counts(&tile, &all_up), (3, 0, 3));
    assert_eq!(tile_level(&tile, &all_up), TileLevel::Normal);
    format_tile_value(&mut buf, &tile, &all_up, "en", None);
    assert_eq!(buf, "3/3");

    let one_down = replica_with(&[
        ("binary_sensor.caddy", "on", None),
        ("sensor.container_db_state", "exited", None),
        ("binary_sensor.backup", "on", None),
    ]);
    assert_eq!(service_counts(&tile, &one_down), (2, 1, 3));
    assert_eq!(tile_level(&tile, &one_down), TileLevel::Crit);
    format_tile_value(&mut buf, &tile, &one_down, "en", None);
    assert_eq!(buf, "2/3");
}

#[test]
fn spark_cache_rebuilds_only_on_change() {
    let mut store = HistoryStore::new();
    let id = eref("sensor.cpu");
    let s = store.bind(&id).unwrap();
    for m in 0..60u32 {
        store.record(s, f64::from(1_000_000 + m * 60), (m % 50) as f32);
    }
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(160.0, 40.0));
    let mut cache = SparkCache::new();

    // frame 1: initial build
    let pts = cache.ensure(&id, rect, &store);
    assert!(!pts.is_empty());
    assert!(
        pts.len() <= (rect.width() / 2.0) as usize,
        "≤ 1 pt per 2 px"
    );
    assert_eq!(cache.rebuilds(), 1);

    // frame 2 & 3 with same revision and rect: no rebuild
    let _ = cache.ensure(&id, rect, &store);
    let _ = cache.ensure(&id, rect, &store);
    assert_eq!(cache.rebuilds(), 1);

    // new sample bumps revision -> exactly one rebuild
    store.record(s, f64::from(1_000_000 + 61 * 60), 75.0);
    let _ = cache.ensure(&id, rect, &store);
    assert_eq!(cache.rebuilds(), 2);
}

#[test]
fn swipe_switches_servers() {
    let (mut shell, _server, mut host) = headless_shell();
    shell.set_page(Page::Dashboard, &mut host);
    assert_eq!(shell.ui.dashboard.selected, 0);
    let cam_before = shell.state.camera.pose();

    // horizontal swipe left (>= 80 px) -> next server (1); camera must not orbit
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos: Vec2::new(400.0, 200.0),
            button: PointerButton::Touch,
        },
        10,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Move {
            id: 1,
            pos: Vec2::new(280.0, 205.0),
        },
        20,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Up {
            id: 1,
            pos: Vec2::new(280.0, 205.0),
        },
        30,
        &mut host,
    );
    assert_eq!(shell.ui.dashboard.selected, 1);
    assert_eq!(
        shell.state.camera.pose().yaw_deg,
        cam_before.yaw_deg,
        "no 3D orbit on the dashboard page"
    );

    // mostly vertical drag must not switch back
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos: Vec2::new(200.0, 100.0),
            button: PointerButton::Touch,
        },
        40,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Move {
            id: 1,
            pos: Vec2::new(290.0, 250.0),
        },
        50,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Up {
            id: 1,
            pos: Vec2::new(290.0, 250.0),
        },
        60,
        &mut host,
    );
    assert_eq!(shell.ui.dashboard.selected, 1);

    // horizontal swipe right -> previous server (0)
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos: Vec2::new(200.0, 200.0),
            button: PointerButton::Touch,
        },
        70,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Move {
            id: 1,
            pos: Vec2::new(320.0, 202.0),
        },
        80,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Up {
            id: 1,
            pos: Vec2::new(320.0, 202.0),
        },
        90,
        &mut host,
    );
    assert_eq!(shell.ui.dashboard.selected, 0);
}

#[test]
fn tab_bar_switches_page() {
    let ctx = egui::Context::default();
    let i18n = I18n::new("en");
    let mut page = DashboardPage::new();
    assert_eq!(page.page, Page::Scene3d);

    // first pass to lay out the "3D | Dashboard" pill and find the "Dashboard" button rect
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(800.0, 480.0),
        )),
        ..Default::default()
    };
    let mut pill = None;
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw.clone(), |root| {
            page.show_tab_bar(root.ctx(), &i18n);
            pill = root
                .ctx()
                .memory(|m| m.area_rect(egui::Id::unique("viewer-page-tabs")));
        });
        out.textures_delta.clear();
    }
    let pill = pill.expect("tab bar laid out");
    let click_at = |page: &mut DashboardPage, pos: egui::Pos2| {
        for pressed in [true, false] {
            let mut input = raw.clone();
            input.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let mut out = ctx.run_ui(input, |root| {
                page.show_tab_bar(root.ctx(), &i18n);
            });
            out.textures_delta.clear();
        }
    };
    click_at(&mut page, egui::pos2(pill.right() - 24.0, pill.center().y));
    assert_eq!(page.page, Page::Dashboard);
    click_at(&mut page, egui::pos2(pill.left() + 18.0, pill.center().y));
    assert_eq!(page.page, Page::Scene3d);
}

#[test]
fn page_requests_history_once() {
    let (mut shell, server, mut host) = headless_shell();
    // on the 3D page: no GetHistory yet
    assert!(server.try_recv().is_none());

    // opening the dashboard page sends one GetHistory for its tiles' entities
    shell.set_page(Page::Dashboard, &mut host);
    let Some(ClientMsg::GetHistory { entities }) = server.try_recv() else {
        panic!("expected GetHistory on opening the dashboard page");
    };
    assert_eq!(
        entities,
        vec![
            eref("sensor.zima_processor_use"),
            eref("sensor.zima_memory_use_percent"),
            eref("sensor.nas_processor_use"),
        ]
    );
    assert!(server.try_recv().is_none());

    // further wakes or closing & reopening in the same session do not ask again
    shell.wake(100, &mut host);
    shell.set_page(Page::Scene3d, &mut host);
    shell.set_page(Page::Dashboard, &mut host);
    assert!(server.try_recv().is_none());
}

#[test]
fn dashboard_page_idle_schedules_nothing() {
    let (mut shell, server, mut host) = headless_shell();
    shell.set_page(Page::Dashboard, &mut host);
    let _ = server.try_recv(); // GetHistory

    // with no changes on the dashboard page, next_wake_ms is None (0 frames idle)
    assert_eq!(shell.next_wake_ms(), None);

    // a change to a hidden 3D scene entity (light.demo) does not wake the dashboard
    let before = host.redraws;
    server
        .send(ServerMsg::EntityDelta(vec![EntityDiff::Change {
            id: eref("light.demo"),
            state: Some("on".into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: Some(10.0),
            last_updated: Some(10.0),
        }]))
        .unwrap();
    shell.wake(100, &mut host);
    assert_eq!(host.redraws, before);
    assert_eq!(shell.next_wake_ms(), None);
}

// --- P8.6.2: the dashboard page in the design's layout

fn page_texts(out: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match s {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_owned(),
                t.visual_bounding_rect().center(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut v = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut v);
    }
    v
}

fn dash_pass(shell: &mut Shell, host: &mut FakeHost, now: u64) -> Vec<(String, egui::Pos2)> {
    shell.ui_pass_for_test(now, host);
    page_texts(&shell.ui_pass_for_test(now + 16, host))
}

fn click_text(shell: &mut Shell, host: &mut FakeHost, label: &str, now: u64) {
    let t = dash_pass(shell, host, now);
    let at = t
        .iter()
        .find(|(x, _)| x == label)
        .unwrap_or_else(|| panic!("{label}: {:?}", t.iter().map(|x| &x.0).collect::<Vec<_>>()))
        .1;
    for pressed in [true, false] {
        host.events.push(egui::Event::PointerMoved(at));
        host.events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        shell.ui_pass_for_test(now + 40, host);
    }
}

/// A KPI whose entity has no state is left out; the others show.
#[test]
fn tiles_without_data_hidden() {
    let (mut shell, server, mut host) = headless_shell();
    shell.set_window((1440, 900), 1.0);
    host.size = Some((1440.0, 900.0));
    shell.set_page(Page::Dashboard, &mut host);
    // the NAS has a CPU tile only; ZimaBoard has CPU + RAM, RAM without a state now
    server
        .send(ServerMsg::EntityDelta(vec![EntityDiff::Remove {
            id: eref("sensor.zima_memory_use_percent"),
        }]))
        .unwrap();
    shell.wake(10, &mut host);
    let t: Vec<String> = dash_pass(&mut shell, &mut host, 20)
        .into_iter()
        .map(|x| x.0)
        .collect();
    assert!(t.iter().any(|x| x == "CPU"), "{t:?}");
    assert!(!t.iter().any(|x| x == "RAM"), "{t:?}");
}

#[test]
fn server_tabs_switch() {
    let (mut shell, _server, mut host) = headless_shell();
    shell.set_window((1440, 900), 1.0);
    host.size = Some((1440.0, 900.0));
    shell.set_page(Page::Dashboard, &mut host);
    assert_eq!(shell.ui.dashboard.selected, 0);
    click_text(&mut shell, &mut host, "NAS", 20);
    assert_eq!(shell.ui.dashboard.selected, 1);
    let t: Vec<String> = dash_pass(&mut shell, &mut host, 200)
        .into_iter()
        .map(|x| x.0)
        .collect();
    assert!(t.iter().any(|x| x == "NAS"), "the NAS is the title now");
}

#[test]
fn thresholds_button_opens_setup() {
    let (mut shell, server, mut host) = headless_shell();
    server
        .send(ServerMsg::Welcome {
            role: floorlight_protocol::Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    shell.set_window((1440, 900), 1.0);
    host.size = Some((1440.0, 900.0));
    shell.set_page(Page::Dashboard, &mut host);
    click_text(&mut shell, &mut host, "Thresholds", 20);
    shell.ui_pass_for_test(120, &mut host);
    assert!(shell.ui.dashboard_setup.open);
}

#[test]
fn services_table_sorted_by_status_then_name() {
    use floorlight_ui::dashboard::view::{ServiceStatus, service_rows};
    let replica = replica_with(&[
        ("binary_sensor.zima_web", "on", None),
        ("binary_sensor.zima_db", "off", None),
        ("binary_sensor.zima_app", "on", None),
        ("binary_sensor.zima_cache", "unavailable", None),
    ]);
    let tile = Tile::new(
        Metric::Services,
        vec![
            eref("binary_sensor.zima_web"),
            eref("binary_sensor.zima_db"),
            eref("binary_sensor.zima_app"),
            eref("binary_sensor.zima_cache"),
        ],
    );
    let rows = service_rows(&tile, &replica);
    let got: Vec<(&str, ServiceStatus)> = rows
        .iter()
        .map(|r| (r.entity.id.as_str(), r.status))
        .collect();
    assert_eq!(
        got,
        [
            ("binary_sensor.zima_db", ServiceStatus::Down),
            ("binary_sensor.zima_cache", ServiceStatus::Unknown),
            ("binary_sensor.zima_app", ServiceStatus::Up),
            ("binary_sensor.zima_web", ServiceStatus::Up),
        ]
    );
}
