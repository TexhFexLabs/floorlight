//! Floors management (P2.2.5): the editor's floors dialog and the top floor's roof.

use floorlight_house::edit::EditCommand;
use floorlight_house::{
    FloorId, House, ROOF_OVERHANG_M, ROOF_PITCH_DEG, ROOF_THICKNESS_M, Roof, RoofKind,
};

use super::Editor;
use crate::I18n;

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
    /// Four slopes (1.3).
    Hip,
    /// One slope (1.3).
    Shed,
}

impl RoofChoice {
    pub fn of(roof: Option<Roof>) -> Self {
        match roof.map(|r| r.kind) {
            None => Self::None,
            Some(RoofKind::Flat { .. }) => Self::Flat,
            Some(RoofKind::Gable { .. }) => Self::Gable,
            Some(RoofKind::Hip { .. }) => Self::Hip,
            Some(RoofKind::Shed { .. }) => Self::Shed,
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
        RoofChoice::Hip => RoofKind::Hip { pitch_deg: 30.0 },
        RoofChoice::Shed => RoofKind::Shed {
            dir_deg: 90.0,
            pitch_deg: 15.0,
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
        let t = crate::ds::tokens(ui.ctx());
        crate::ds::surfaces::Section::separator(ui);
        let mut args = fluent_bundle::FluentArgs::new();
        args.set("name", f.name.clone());
        ui.label(crate::ds::text::body(
            i18n.t_args("floors-roof-title", Some(&args)),
            &t,
        ));
        let mut choice = RoofChoice::of(*form);
        let before = choice;
        let (none, flat, gable, hip, shed) = (
            i18n.t("floors-roof-none"),
            i18n.t("floors-roof-flat"),
            i18n.t("floors-roof-gable"),
            i18n.t("floors-roof-hip"),
            i18n.t("floors-roof-shed"),
        );
        crate::ds::widgets::Segmented::new(
            "roof-kind",
            &mut choice,
            &[
                (RoofChoice::None, none.as_ref()),
                (RoofChoice::Flat, flat.as_ref()),
                (RoofChoice::Gable, gable.as_ref()),
                (RoofChoice::Hip, hip.as_ref()),
                (RoofChoice::Shed, shed.as_ref()),
            ],
        )
        .show(ui);
        if choice != before {
            *form = roof_of_choice(*form, choice);
            pending.push(EditCommand::SetRoof {
                floor: f.id.clone(),
                roof: *form,
            });
        }
        let Some(roof) = form.as_mut() else {
            return;
        };
        let mut done = false;
        let num = |ui: &mut egui::Ui,
                   key: &str,
                   v: &mut f32,
                   (lo, hi): (f32, f32),
                   unit: &str,
                   speed: f32,
                   decimals: usize| {
            super::form::row(ui, &t, &i18n.t(key), |ui| {
                let r = crate::ds::widgets::NumberField::new(v)
                    .speed(speed)
                    .range(lo..=hi)
                    .decimals(decimals)
                    .suffix(unit)
                    .show(ui);
                committed(&r)
            })
        };
        match &mut roof.kind {
            RoofKind::Flat { thickness } => {
                done |= num(
                    ui,
                    "floors-roof-thickness",
                    thickness,
                    ROOF_THICKNESS_M,
                    " m",
                    0.01,
                    2,
                );
            }
            RoofKind::Gable {
                ridge_deg,
                pitch_deg,
            } => {
                done |= num(
                    ui,
                    "floors-roof-pitch",
                    pitch_deg,
                    ROOF_PITCH_DEG,
                    "°",
                    0.5,
                    0,
                );
                done |= num(
                    ui,
                    "floors-roof-ridge",
                    ridge_deg,
                    (0.0, 180.0),
                    "°",
                    1.0,
                    0,
                );
            }
            RoofKind::Hip { pitch_deg } => {
                done |= num(
                    ui,
                    "floors-roof-pitch",
                    pitch_deg,
                    ROOF_PITCH_DEG,
                    "°",
                    0.5,
                    0,
                );
            }
            RoofKind::Shed { dir_deg, pitch_deg } => {
                done |= num(
                    ui,
                    "floors-roof-pitch",
                    pitch_deg,
                    ROOF_PITCH_DEG,
                    "°",
                    0.5,
                    0,
                );
                done |= num(
                    ui,
                    "floors-roof-slope-dir",
                    dir_deg,
                    (0.0, 359.0),
                    "°",
                    1.0,
                    0,
                );
            }
        }
        done |= num(
            ui,
            "floors-roof-overhang",
            &mut roof.overhang,
            ROOF_OVERHANG_M,
            " m",
            0.01,
            2,
        );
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
        let title = i18n.t("floors-title");
        crate::ds::surfaces::Dialog::new("floors", &title)
            .width(520.0)
            .floating(egui::Align2::LEFT_TOP, egui::vec2(140.0, 132.0))
            .open(&mut open)
            .show(ctx, |ui| {
                use crate::ds::widgets::{IconButton, NumberField, TextField};
                let t = crate::ds::tokens(ui.ctx());
                egui::Grid::new("floors")
                    .num_columns(4)
                    .spacing(egui::vec2(8.0, 6.0))
                    .show(ui, |ui| {
                        ui.label(crate::ds::text::eyebrow(&i18n.t("floors-name"), &t));
                        ui.label(crate::ds::text::eyebrow(&i18n.t("floors-elevation"), &t));
                        ui.label(crate::ds::text::eyebrow(&i18n.t("floors-height"), &t));
                        ui.allocate_space(egui::Vec2::ZERO);
                        ui.end_row();
                        let n = house.floors.len();
                        let (up, down, del) = (
                            i18n.t("floors-up"),
                            i18n.t("floors-down"),
                            i18n.t("editor-delete"),
                        );
                        for (i, f) in house.floors.iter().enumerate() {
                            let form = self
                                .floor_forms
                                .entry(f.id.clone())
                                .or_insert_with(|| (f.name.clone(), f.elevation, f.height));
                            // a grid cell is only as wide as asked for
                            let name = ui
                                .allocate_ui(egui::vec2(170.0, t.touch(34.0)), |ui| {
                                    ui.set_min_width(170.0);
                                    TextField::new(&mut form.0).width(170.0).show(ui)
                                })
                                .inner;
                            if name.lost_focus()
                                && form.0.trim() != f.name
                                && !form.0.trim().is_empty()
                            {
                                pending.push(EditCommand::RenameFloor {
                                    floor: f.id.clone(),
                                    name: form.0.trim().to_owned(),
                                });
                            }
                            let levels = [
                                NumberField::new(&mut form.1).suffix(" m").show(ui),
                                NumberField::new(&mut form.2)
                                    .range(0.5..=20.0)
                                    .suffix(" m")
                                    .show(ui),
                            ];
                            if levels.iter().any(committed) {
                                pending.push(EditCommand::SetFloorLevels {
                                    floor: f.id.clone(),
                                    elevation: form.1,
                                    height: form.2,
                                });
                            }
                            ui.horizontal(|ui| {
                                let mut icon = |on: bool, icon, tip: &str| {
                                    ui.add_enabled_ui(on, |ui| {
                                        IconButton::new(icon).tooltip(tip).show(ui)
                                    })
                                    .inner
                                    .clicked()
                                };
                                if icon(i > 0, crate::ds::icon::Icon::ArrowUp, &up) {
                                    pending.push(EditCommand::MoveFloor {
                                        floor: f.id.clone(),
                                        to_index: i - 1,
                                    });
                                }
                                if icon(i + 1 < n, crate::ds::icon::Icon::ArrowDown, &down) {
                                    pending.push(EditCommand::MoveFloor {
                                        floor: f.id.clone(),
                                        to_index: i + 1,
                                    });
                                }
                                if icon(n > 1, crate::ds::icon::Icon::Trash2, &del) {
                                    self.confirm_delete = Some(f.id.clone());
                                }
                            });
                            ui.end_row();
                        }
                    });
                self.roof_row(ui, i18n, house, &mut pending);
                self.underlay_row(ui, i18n, house, &mut pending);
                crate::ds::surfaces::Section::separator(ui);
                if super::form::action(
                    ui,
                    &i18n.t("floors-add"),
                    crate::ds::widgets::ButtonKind::Secondary,
                ) {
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
            let title = i18n.t("floors-delete-title");
            crate::ds::surfaces::Dialog::new("floor-delete", &title)
                .width(320.0)
                .show(ctx, |ui| {
                    let t = crate::ds::tokens(ui.ctx());
                    ui.label(crate::ds::text::body(
                        i18n.t_args("editor-floor-delete-confirm", Some(&args)),
                        &t,
                    ));
                    ui.horizontal(|ui| {
                        use crate::ds::widgets::ButtonKind;
                        if super::form::action(ui, &i18n.t("editor-delete"), ButtonKind::Danger) {
                            pending.push(EditCommand::DeleteFloor { floor: id.clone() });
                            self.confirm_delete = None;
                        }
                        if super::form::action(ui, &i18n.t("editor-cancel"), ButtonKind::Ghost) {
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
