//! Mini overlay above server objects (P4.4.4): 120 × 44 px with CPU and RAM bars, a
//! status dot (green / amber / red / grey offline), a warning/critical marker at
//! `Important` density, and tap-to-open the server's dashboard page.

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
/// Constant screen size (logical px, P4.4.4).
pub const SERVER_MINI_SIZE: egui::Vec2 = egui::vec2(120.0, 44.0);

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
    pub fn dot_color(self) -> egui::Color32 {
        match self {
            Self::Offline => egui::Color32::from_gray(140),
            Self::Ok => egui::Color32::from_rgb(80, 200, 120),
            Self::Warn => egui::Color32::from_rgb(245, 175, 50),
            Self::Crit => egui::Color32::from_rgb(235, 85, 75),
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

fn draw_bar(
    painter: &egui::Painter,
    rect: egui::Rect,
    label: &str,
    frac: Option<f32>,
    fill: egui::Color32,
    alpha: f32,
) {
    let text_col = egui::Color32::from_gray(190).linear_multiply(alpha);
    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(9.5),
        text_col,
    );
    let track = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 26.0, rect.center().y - 3.5),
        egui::pos2(rect.right(), rect.center().y + 3.5),
    );
    painter.rect_filled(
        track,
        2.0,
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 28).linear_multiply(alpha),
    );
    if let Some(f) = frac {
        let w = (track.width() * f.clamp(0.0, 1.0)).max(if f > 0.0 { 2.0 } else { 0.0 });
        let bar = egui::Rect::from_min_size(track.min, egui::vec2(w, track.height()));
        painter.rect_filled(bar, 2.0, fill.linear_multiply(alpha));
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
        SERVER_MINI_SIZE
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
        let alpha = ctx.alpha;
        let (rect, resp) = ui.allocate_exact_size(SERVER_MINI_SIZE, egui::Sense::click());
        let painter = ui.painter_at(rect);

        let bg = egui::Color32::from_rgba_unmultiplied(18, 28, 42, 225).linear_multiply(alpha);
        let border_col = if sum.status.is_alert() {
            sum.status.dot_color()
        } else {
            egui::Color32::from_rgba_unmultiplied(120, 165, 200, 150)
        }
        .linear_multiply(alpha);
        painter.rect(
            rect,
            6.0,
            bg,
            egui::Stroke::new(if sum.status.is_alert() { 1.5 } else { 1.0 }, border_col),
            egui::StrokeKind::Inside,
        );

        // Status dot (left) + alert marker "!" when warn/crit
        let dot_pos = egui::pos2(rect.left() + 10.0, rect.top() + 11.0);
        let dot_col = sum.status.dot_color().linear_multiply(alpha);
        painter.circle_filled(dot_pos, 4.5, dot_col);
        if sum.status.is_alert() {
            painter.text(
                egui::pos2(rect.left() + 10.0, rect.bottom() - 12.0),
                egui::Align2::CENTER_CENTER,
                "!",
                egui::FontId::proportional(13.0),
                dot_col,
            );
        }

        // CPU & RAM bars
        let bar_col = if sum.status.is_alert() {
            sum.status.dot_color()
        } else {
            egui::Color32::from_rgb(96, 178, 224)
        };
        let cpu_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 20.0, rect.top() + 5.0),
            egui::pos2(rect.right() - 8.0, rect.top() + 20.0),
        );
        let ram_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 20.0, rect.top() + 23.0),
            egui::pos2(rect.right() - 8.0, rect.top() + 38.0),
        );
        draw_bar(&painter, cpu_rect, "CPU", sum.cpu, bar_col, alpha);
        draw_bar(&painter, ram_rect, "RAM", sum.ram, bar_col, alpha);

        if resp.clicked() {
            *ctx.open_dashboard = Some(self.server.clone());
        }
    }
}
