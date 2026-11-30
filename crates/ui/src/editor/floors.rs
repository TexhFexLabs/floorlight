//! Floors management (P2.2.5): the floor switcher (viewer and editor) and the editor's
//! floors window.

use floorlight_house::edit::EditCommand;
use floorlight_house::{
    FloorId, House, ROOF_OVERHANG_M, ROOF_PITCH_DEG, ROOF_THICKNESS_M, Roof, RoofKind,
};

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

/// The floor a roof row is offered for: the highest one (the last of equals).
pub fn top_floor(house: &House) -> Option<usize> {
    // `max_by` returns the last of equal elements
    (0..house.floors.len()).max_by(|&a, &b| {
        house.floors[a]
            .elevation
            .total_cmp(&house.floors[b].elevation)
    })
}

/// The three choices of the roof row (P7.6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofChoice {
    None,
    Flat,
    Gable,
}

impl RoofChoice {
    pub fn of(roof: Option<Roof>) -> Self {
        match roof.map(|r| r.kind) {
            None => Self::None,
            Some(RoofKind::Flat { .. }) => Self::Flat,
            Some(RoofKind::Gable { .. }) => Self::Gable,
        }
    }
}

/// Default overhang of a new roof, metres.
const NEW_ROOF_OVERHANG_M: f32 = 0.5;

/// `roof` switched to `choice`: the same roof if it already is that kind, otherwise a
/// default roof of that kind keeping the overhang.
pub fn roof_of_choice(roof: Option<Roof>, choice: RoofChoice) -> Option<Roof> {
    if RoofChoice::of(roof) == choice {
        return roof;
    }
    let overhang = roof.map_or(NEW_ROOF_OVERHANG_M, |r| r.overhang);
    let kind = match choice {
        RoofChoice::None => return None,
        RoofChoice::Flat => RoofKind::Flat { thickness: 0.25 },
        RoofChoice::Gable => RoofKind::Gable {
            ridge_deg: 0.0,
            pitch_deg: 35.0,
        },
    };
    Some(Roof { kind, overhang })
}

/// Whether a value field's edit is done (not mid-drag).
fn committed(r: &egui::Response) -> bool {
    r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())
}

impl Editor {
    /// The roof row of the top floor: none, flat or gable, and their values.
    fn roof_row(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        pending: &mut Vec<EditCommand>,
    ) {
        let Some(top) = top_floor(house) else {
            return;
        };
        let f = &house.floors[top];
        if self.roof_form.as_ref().is_none_or(|(id, _)| *id != f.id) {
            self.roof_form = Some((f.id.clone(), f.roof));
        }
        let Some((_, form)) = self.roof_form.as_mut() else {
            return;
        };
        ui.separator();
        let mut args = fluent_bundle::FluentArgs::new();
        args.set("name", f.name.clone());
        ui.strong(i18n.t_args("floors-roof-title", Some(&args)));
        let choice = RoofChoice::of(*form);
        ui.horizontal(|ui| {
            for (c, key) in [
                (RoofChoice::None, "floors-roof-none"),
                (RoofChoice::Flat, "floors-roof-flat"),
                (RoofChoice::Gable, "floors-roof-gable"),
            ] {
                let b = egui::Button::selectable(choice == c, i18n.t(key))
                    .min_size(egui::vec2(48.0, 32.0));
                if ui.add(b).clicked() && choice != c {
                    *form = roof_of_choice(*form, c);
                    pending.push(EditCommand::SetRoof {
                        floor: f.id.clone(),
                        roof: *form,
                    });
                }
            }
        });
        let Some(roof) = form.as_mut() else {
            return;
        };
        let mut done = false;
        let range = |(lo, hi): (f32, f32)| lo..=hi;
        egui::Grid::new("roof").num_columns(2).show(ui, |ui| {
            match &mut roof.kind {
                RoofKind::Flat { thickness } => {
                    ui.label(i18n.t("floors-roof-thickness"));
                    let r = ui.add(
                        egui::DragValue::new(thickness)
                            .speed(0.01)
                            .range(range(ROOF_THICKNESS_M))
                            .fixed_decimals(2)
                            .suffix(" m"),
                    );
                    done |= committed(&r);
                    ui.end_row();
                }
                RoofKind::Gable {
                    ridge_deg,
                    pitch_deg,
                } => {
                    ui.label(i18n.t("floors-roof-pitch"));
                    let r = ui.add(
                        egui::DragValue::new(pitch_deg)
                            .speed(0.5)
                            .range(range(ROOF_PITCH_DEG))
                            .fixed_decimals(0)
                            .suffix("°"),
                    );
                    done |= committed(&r);
                    ui.end_row();
                    ui.label(i18n.t("floors-roof-ridge"));
                    let r = ui.add(
                        egui::DragValue::new(ridge_deg)
                            .speed(1.0)
                            .range(0.0..=180.0)
                            .fixed_decimals(0)
                            .suffix("°"),
                    );
                    done |= committed(&r);
                    ui.end_row();
                }
            }
            ui.label(i18n.t("floors-roof-overhang"));
            let r = ui.add(
                egui::DragValue::new(&mut roof.overhang)
                    .speed(0.01)
                    .range(range(ROOF_OVERHANG_M))
                    .fixed_decimals(2)
                    .suffix(" m"),
            );
            done |= committed(&r);
            ui.end_row();
        });
        if done {
            pending.push(EditCommand::SetRoof {
                floor: f.id.clone(),
                roof: Some(*roof),
            });
        }
    }

    /// The floors window: rename, levels, order, delete (with confirmation), the top
    /// floor's roof and add.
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
                        let small = egui::vec2(28.0, 28.0);
                        let icon = |ui: &mut egui::Ui, on: bool, icon| {
                            ui.add_enabled_ui(on, |ui| crate::ds::icon::button(ui, icon, small))
                                .inner
                                .clicked()
                        };
                        if icon(ui, i > 0, crate::ds::icon::Icon::ArrowUp) {
                            pending.push(EditCommand::MoveFloor {
                                floor: f.id.clone(),
                                to_index: i - 1,
                            });
                        }
                        if icon(ui, i + 1 < n, crate::ds::icon::Icon::ArrowDown) {
                            pending.push(EditCommand::MoveFloor {
                                floor: f.id.clone(),
                                to_index: i + 1,
                            });
                        }
                        if icon(ui, n > 1, crate::ds::icon::Icon::Trash2) {
                            self.confirm_delete = Some(f.id.clone());
                        }
                        ui.end_row();
                    }
                });
                self.roof_row(ui, i18n, house, &mut pending);
                ui.separator();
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
            self.roof_form = None;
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
