//! Floors management (P2.2.5): the floor switcher (viewer and editor) and the editor's
//! floors window.

use floorlight_house::edit::EditCommand;
use floorlight_house::{FloorId, House};

use super::Editor;
use crate::I18n;

/// Buttons at the bottom left to pick the floor (and "All" in the viewer). Shown only for
/// houses with two or more floors. Returns the new choice when one was clicked.
pub fn floor_switcher(
    ctx: &egui::Context,
    chrome: &mut crate::chrome::Chrome,
    i18n: &I18n,
    house: &House,
    current: Option<usize>,
    allow_all: bool,
) -> Option<Option<usize>> {
    if house.floors.len() < 2 {
        return None;
    }
    let mut choice = None;
    chrome.show(
        ctx,
        crate::chrome::Slot::BottomLeft,
        "floor-switcher",
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if allow_all
                        && ui
                            .selectable_label(current.is_none(), i18n.t("floors-all"))
                            .clicked()
                    {
                        choice = Some(None);
                    }
                    for (i, f) in house.floors.iter().enumerate() {
                        let label = egui::Button::selectable(current == Some(i), f.name.as_str())
                            .min_size(egui::vec2(48.0, 32.0));
                        if ui.add(label).clicked() {
                            choice = Some(Some(i));
                        }
                    }
                });
            });
        },
    );
    choice
}

impl Editor {
    /// The floors window: rename, levels, order, delete (with confirmation) and add.
    pub fn show_floors(&mut self, ctx: &egui::Context, i18n: &I18n, house: &House) {
        if !self.floors_open {
            return;
        }
        let mut open = true;
        let mut pending = Vec::new();
        egui::Window::new(i18n.t("floors-title"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("floors").num_columns(6).show(ui, |ui| {
                    ui.strong(i18n.t("floors-name"));
                    ui.strong(i18n.t("floors-elevation"));
                    ui.strong(i18n.t("floors-height"));
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    let n = house.floors.len();
                    for (i, f) in house.floors.iter().enumerate() {
                        let form = self
                            .floor_forms
                            .entry(f.id.clone())
                            .or_insert_with(|| (f.name.clone(), f.elevation, f.height));
                        if ui.text_edit_singleline(&mut form.0).lost_focus()
                            && form.0.trim() != f.name
                            && !form.0.trim().is_empty()
                        {
                            pending.push(EditCommand::RenameFloor {
                                floor: f.id.clone(),
                                name: form.0.trim().to_owned(),
                            });
                        }
                        let levels = [
                            ui.add(
                                egui::DragValue::new(&mut form.1)
                                    .speed(0.01)
                                    .fixed_decimals(2)
                                    .suffix(" m"),
                            ),
                            ui.add(
                                egui::DragValue::new(&mut form.2)
                                    .speed(0.01)
                                    .range(0.5..=20.0)
                                    .fixed_decimals(2)
                                    .suffix(" m"),
                            ),
                        ];
                        if levels.iter().any(|r| {
                            r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())
                        }) {
                            pending.push(EditCommand::SetFloorLevels {
                                floor: f.id.clone(),
                                elevation: form.1,
                                height: form.2,
                            });
                        }
                        if ui.add_enabled(i > 0, egui::Button::new("▲")).clicked() {
                            pending.push(EditCommand::MoveFloor {
                                floor: f.id.clone(),
                                to_index: i - 1,
                            });
                        }
                        if ui.add_enabled(i + 1 < n, egui::Button::new("▼")).clicked() {
                            pending.push(EditCommand::MoveFloor {
                                floor: f.id.clone(),
                                to_index: i + 1,
                            });
                        }
                        if ui.add_enabled(n > 1, egui::Button::new("🗑")).clicked() {
                            self.confirm_delete = Some(f.id.clone());
                        }
                        ui.end_row();
                    }
                });
                if ui.button(i18n.t("floors-add")).clicked() {
                    let mut args = fluent_bundle::FluentArgs::new();
                    args.set("number", house.floors.len() + 1);
                    pending.push(EditCommand::AddFloor {
                        name: i18n.t_args("floors-default-name", Some(&args)).into_owned(),
                    });
                }
            });
        if !open {
            self.floors_open = false;
        }
        if let Some(id) = self.confirm_delete.clone() {
            let f = house.floors.iter().find(|f| f.id == id);
            let mut args = fluent_bundle::FluentArgs::new();
            args.set("name", f.map_or(String::new(), |f| f.name.clone()));
            args.set("objects", f.map_or(0, |f| f.objects.len()));
            egui::Window::new(i18n.t("floors-delete-title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(i18n.t_args("editor-floor-delete-confirm", Some(&args)));
                    ui.horizontal(|ui| {
                        if ui.button(i18n.t("editor-delete")).clicked() {
                            pending.push(EditCommand::DeleteFloor { floor: id.clone() });
                            self.confirm_delete = None;
                        }
                        if ui.button(i18n.t("editor-cancel")).clicked() {
                            self.confirm_delete = None;
                        }
                    });
                });
        }
        if !pending.is_empty() {
            // the forms re-read the house after the edits
            self.floor_forms.clear();
        }
        self.pending.extend(pending);
    }

    /// Keeps the edited floor index valid after floors were added, moved or deleted.
    pub fn clamp_floor(&mut self, house: &House) {
        self.floor = self.floor.min(house.floors.len().saturating_sub(1));
    }

    /// The edited floor's id.
    pub fn current_floor<'a>(&self, house: &'a House) -> Option<&'a FloorId> {
        house.floors.get(self.floor).map(|f| &f.id)
    }
}
