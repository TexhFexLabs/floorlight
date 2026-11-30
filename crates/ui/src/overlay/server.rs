//! Mini overlay above server objects (P4.4.4): a callout (P8.2.4) with the server's name
//! and "CPU x % · RAM y %", the disc in the status colour (neutral / amber / red / grey
//! offline), shown at `Important` density on warning/critical; a click opens the floating
//! info card (P8.4.4), whose action opens the server's dashboard page.

use floorlight_core::Replica;
use floorlight_house::OverlayVisibility;
use floorlight_protocol::EntityRef;
use floorlight_protocol::dash::{Metric, ServerDash};
use glam::Vec3;

use super::format::numeric;
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;
use crate::dashboard::tiles::{TileLevel, tile_level};

/// Priority of a server mini overlay (P4.4.4).
pub const SERVER_MINI_PRIORITY: u8 = 60;

/// Overall status of a server, derived from its tiles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ServerStatus {
    /// Every tile entity is `unavailable`, `unknown` or missing.
    Offline,
    /// Online and every tile is within thresholds.
    Ok,
    /// Worst tile is at warning level.
    Warn,
    /// Worst tile is at critical level.
    Crit,
}

impl ServerStatus {
    pub fn dot_color(self, t: &crate::style::Tokens) -> egui::Color32 {
        match self {
            Self::Offline => t.dim,
            Self::Ok => t.ok,
            Self::Warn => t.warn,
            Self::Crit => t.alert,
        }
    }

    pub fn is_alert(self) -> bool {
        matches!(self, Self::Warn | Self::Crit)
    }
}

/// Pure summary used by [`ServerMini`] and tests.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ServerSummary {
    pub status: ServerStatus,
    /// `0.0..=1.0`, from the server's `CpuPercent` tile.
    pub cpu: Option<f32>,
    /// `0.0..=1.0`, from the server's `RamPercent` tile.
    pub ram: Option<f32>,
}

fn is_available(state: &str) -> bool {
    let s = state.trim();
    !s.is_empty() && !s.eq_ignore_ascii_case("unavailable") && !s.eq_ignore_ascii_case("unknown")
}

fn percent_of(server: &ServerDash, metric: Metric, replica: &Replica) -> Option<f32> {
    let tile = server.tiles.iter().find(|t| t.metric == metric)?;
    let entity = tile.entities.first()?;
    let st = replica.view(entity)?;
    let v = numeric(st)? as f32;
    Some((v / 100.0).clamp(0.0, 1.0))
}

/// Computes the status dot and CPU/RAM bar fill of `server`.
pub fn summarize(server: &ServerDash, replica: &Replica) -> ServerSummary {
    let mut any_available = false;
    let mut worst = TileLevel::Normal;
    for tile in &server.tiles {
        for e in &tile.entities {
            if let Some(st) = replica.view(e)
                && is_available(&st.state)
            {
                any_available = true;
            }
        }
        worst = worst.max(tile_level(tile, replica));
    }
    let status = if !any_available {
        ServerStatus::Offline
    } else {
        match worst {
            TileLevel::Normal => ServerStatus::Ok,
            TileLevel::Warn => ServerStatus::Warn,
            TileLevel::Crit => ServerStatus::Crit,
        }
    };
    ServerSummary {
        status,
        cpu: percent_of(server, Metric::CpuPercent, replica),
        ram: percent_of(server, Metric::RamPercent, replica),
    }
}

/// Looks up `server_id` in `replica.dashboards()` and summarises it (`None` if unknown).
pub fn summary_for(server_id: &str, replica: &Replica) -> Option<ServerSummary> {
    let srv = replica.dashboards()?.server(server_id)?;
    Some(summarize(srv, replica))
}

/// The callout's sub line: "CPU 71 % · RAM 40 %", or "Offline".
pub fn server_sub(out: &mut String, sum: &ServerSummary, i18n: &crate::I18n) {
    use std::fmt::Write;
    out.clear();
    if sum.status == ServerStatus::Offline {
        out.push_str(&i18n.t("overlay-server-offline"));
        return;
    }
    for (label, v) in [("CPU", sum.cpu), ("RAM", sum.ram)] {
        if let Some(v) = v {
            if !out.is_empty() {
                out.push_str(" · ");
            }
            let _ = write!(out, "{label} {:.0} %", v * 100.0);
        }
    }
}

/// Mini overlay anchored above a server object in the 3D scene.
pub struct ServerMini {
    anchor: Vec3,
    floor: usize,
    server: Box<str>,
    visibility: OverlayVisibility,
    entities: Vec<EntityRef>,
}

impl ServerMini {
    pub fn new(
        anchor: Vec3,
        floor: usize,
        server: Box<str>,
        visibility: OverlayVisibility,
        entities: Vec<EntityRef>,
    ) -> Self {
        Self {
            anchor,
            floor,
            server,
            visibility,
            entities,
        }
    }

    pub fn server_id(&self) -> &str {
        &self.server
    }
}

impl OverlayWidget for ServerMini {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }

    fn priority(&self) -> u8 {
        SERVER_MINI_PRIORITY
    }

    fn importance(&self, replica: &Replica) -> Importance {
        if summary_for(&self.server, replica).is_some_and(|s| s.status.is_alert()) {
            Importance::Important
        } else {
            Importance::Normal
        }
    }

    fn size_hint(&self) -> egui::Vec2 {
        super::callout::size(1)
    }

    fn callout(&self) -> bool {
        true
    }

    fn floor(&self) -> usize {
        self.floor
    }

    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }

    fn class(&self) -> Class {
        Class::Numeric
    }

    fn visibility(&self) -> OverlayVisibility {
        self.visibility
    }

    fn has_content(&self, replica: &Replica) -> bool {
        replica
            .dashboards()
            .and_then(|d| d.server(&self.server))
            .is_some()
    }

    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let Some(srv) = ctx
            .replica
            .dashboards()
            .and_then(|d| d.server(&self.server))
        else {
            return;
        };
        let sum = summarize(srv, ctx.replica);
        let t = crate::ds::tokens(ui.ctx());
        let mut sub = String::new();
        server_sub(&mut sub, &sum, ctx.i18n);
        let (tone, border) = match sum.status {
            ServerStatus::Ok => (t.text, None),
            ServerStatus::Offline => (t.dim, None),
            s => {
                let c = s.dot_color(&t);
                (c, Some(super::callout::status_border(c)))
            }
        };
        let icon = if sum.status.is_alert() {
            crate::ds::icon::Icon::TriangleAlert
        } else {
            crate::ds::icon::Icon::Server
        };
        let r = super::callout::show(
            ui,
            ("server-mini", ctx.id.0),
            ctx.anchor,
            ctx.mirrored,
            &super::callout::Callout {
                icon,
                tone,
                border,
                name: &srv.name,
                lines: &[sub.as_str()],
            },
        );
        let resp = r.body.union(r.disc);
        if resp.clicked() {
            // the floating info card; its "Open dashboard" goes on (P8.4.4)
            *ctx.open_card = Some(crate::info_card::InfoTarget::Server(self.server.clone()));
        }
    }
}
