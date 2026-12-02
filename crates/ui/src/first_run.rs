//! The first-run page (P8.6.5, design spec §5.7): with no house and no Home Assistant
//! the 3D view shows a welcome card with three ways in: connect to a hub, connect Home
//! Assistant, import a house. Connected to a hub with Home Assistant but no house yet (the
//! add-on's clean install, P8.R.4), an admin gets two: draw the house, import a plan.

use floorlight_core::Replica;
use floorlight_house::House;
use floorlight_protocol::ConnectionState;

use crate::I18n;
use crate::ds::icon::Icon;

/// The path the user picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRunPick {
    Hub,
    HomeAssistant,
    Import,
    /// Open the editor on the empty house.
    Draw,
}

/// Which first-run card to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRun {
    /// No house and no Home Assistant: the three ways in.
    Welcome,
    /// Connected, no house yet, and this device is an admin: draw or import.
    Setup,
}

/// The card for this state, if any: an empty house and either no connection (Welcome) or
/// a connected admin (Setup, P8.R.4).
pub fn first_run(house: &House, replica: &Replica) -> Option<FirstRun> {
    let empty = house
        .floors
        .iter()
        .all(|f| f.walls.is_empty() && f.rooms.is_empty() && f.objects.is_empty());
    if !empty {
        return None;
    }
    if replica.connection() != ConnectionState::Connected {
        Some(FirstRun::Welcome)
    } else if replica.role() == Some(floorlight_protocol::Role::Admin) {
        Some(FirstRun::Setup)
    } else {
        None
    }
}

/// No floor has walls, rooms or objects, and Home Assistant is not connected.
pub fn is_first_run(house: &House, replica: &Replica) -> bool {
    first_run(house, replica) == Some(FirstRun::Welcome)
}

/// Draws the welcome card centred in `stage`; returns the path the user picked.
pub fn show(
    ctx: &egui::Context,
    stage: egui::Rect,
    i18n: &I18n,
    mode: FirstRun,
) -> Option<FirstRunPick> {
    use crate::ds::text;
    let t = crate::ds::tokens(ctx);
    let w = 760.0_f32.min(stage.width() - 32.0);
    let narrow = w < 600.0;
    let h = if narrow { 470.0 } else { 300.0 };
    let rect = egui::Rect::from_center_size(stage.center(), egui::vec2(w, h));
    let mut pick = None;
    crate::ds::surfaces::GlassPanel::new("first-run")
        .rect(rect)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                ui.painter().rect_filled(r, t.radius.input, t.accent);
                crate::ds::icon::paint(ui.painter(), Icon::FlCube, r.shrink(8.0), t.on_accent, 2.0);
                ui.add_space(t.space[2]);
                ui.vertical(|ui| {
                    let (title, hint) = match mode {
                        FirstRun::Welcome => ("first-run-title", "first-run-hint"),
                        FirstRun::Setup => ("first-run-setup-title", "first-run-setup-hint"),
                    };
                    ui.label(text::display(i18n.t(title).into_owned(), &t, true));
                    ui.label(text::small(i18n.t(hint).as_ref(), &t).color(t.dim));
                });
            });
            ui.add_space(t.space[4]);
            let welcome = [
                (
                    FirstRunPick::Hub,
                    Icon::Server,
                    "first-run-hub",
                    "first-run-hub-hint",
                ),
                (
                    FirstRunPick::HomeAssistant,
                    Icon::House,
                    "first-run-ha",
                    "first-run-ha-hint",
                ),
                (
                    FirstRunPick::Import,
                    Icon::Upload,
                    "first-run-import",
                    "first-run-import-hint",
                ),
            ];
            let setup = [
                (
                    FirstRunPick::Draw,
                    Icon::PencilRuler,
                    "first-run-draw",
                    "first-run-draw-hint",
                ),
                (
                    FirstRunPick::Import,
                    Icon::Upload,
                    "first-run-import",
                    "first-run-import-hint",
                ),
            ];
            let paths: &[(FirstRunPick, Icon, &str, &str)] = match mode {
                FirstRun::Welcome => &welcome,
                FirstRun::Setup => &setup,
            };
            let gap = t.space[3];
            let cols = if narrow { 1 } else { paths.len() };
            let cw = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
            let mut draw =
                |ui: &mut egui::Ui, (p, icon, title, hint): (FirstRunPick, Icon, &str, &str)| {
                    let r = ui
                        .allocate_ui_with_layout(
                            egui::vec2(cw, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(cw);
                                egui::Frame::new()
                                    .fill(t.card)
                                    .stroke(egui::Stroke::new(1.0, t.line))
                                    .corner_radius(t.radius.section)
                                    .inner_margin(t.space[3])
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_min_height(if narrow { 64.0 } else { 120.0 });
                                        crate::ds::icon::show(ui, icon, 18.0, t.text);
                                        ui.add_space(t.space[1]);
                                        ui.label(text::title(i18n.t(title).into_owned(), &t));
                                        ui.label(
                                            text::small(i18n.t(hint).as_ref(), &t).color(t.dim),
                                        );
                                    })
                                    .response
                            },
                        )
                        .inner;
                    let r = r
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() {
                        ui.painter().rect_stroke(
                            r.rect,
                            t.radius.section,
                            egui::Stroke::new(1.0, t.line2),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() {
                        pick = Some(p);
                    }
                };
            if narrow {
                for &p in paths {
                    draw(ui, p);
                    ui.add_space(gap);
                }
            } else {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &p in paths {
                        draw(ui, p);
                    }
                });
            }
        });
    pick
}
