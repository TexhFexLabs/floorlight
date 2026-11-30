//! The form of an existing room (P4.1.3): its name and the climate sensors its badge
//! shows. A double click inside a room in the plan opens it.

use floorlight_house::edit::{ClimateSlot, EditCommand, EntityTarget};
use floorlight_house::{FloorId, House, RoomId};

use super::picker::Target;
use crate::I18n;

/// The open room form.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomForm {
    pub floor: FloorId,
    pub room: RoomId,
    /// The name being typed.
    pub name: String,
}

impl super::Editor {
    /// Opens the picker for one of the room's climate sensors.
    pub fn choose_climate(&mut self, slot: ClimateSlot) {
        let Some(f) = &self.room_form else { return };
        let (floor, assign) = (
            f.floor.clone(),
            EntityTarget::RoomClimate(f.room.clone(), slot),
        );
        self.open_picker(floor, assign, Target::Climate);
    }

    /// Opens the picker for the room's occupancy sensor (P7.3.2).
    pub fn choose_occupancy(&mut self) {
        let Some(f) = &self.room_form else { return };
        let (floor, assign) = (f.floor.clone(), EntityTarget::RoomOccupancy(f.room.clone()));
        self.open_picker(floor, assign, Target::Occupancy);
    }

    /// Unbinds the room's occupancy sensor.
    pub fn clear_occupancy(&mut self) {
        let Some(f) = &self.room_form else { return };
        self.pending.push(EditCommand::SetEntity {
            floor: f.floor.clone(),
            target: EntityTarget::RoomOccupancy(f.room.clone()),
            entity: None,
        });
    }

    /// Unbinds one of the room's climate sensors.
    pub fn clear_climate(&mut self, slot: ClimateSlot) {
        let Some(f) = &self.room_form else { return };
        self.pending.push(EditCommand::SetEntity {
            floor: f.floor.clone(),
            target: EntityTarget::RoomClimate(f.room.clone(), slot),
            entity: None,
        });
    }

    /// Draws the room form; changes are queued in `pending`.
    pub fn show_room_form(&mut self, ctx: &egui::Context, i18n: &I18n, house: &House) {
        let Some(form) = &mut self.room_form else {
            return;
        };
        let room = house
            .floors
            .iter()
            .find(|f| f.id == form.floor)
            .and_then(|f| f.rooms.iter().find(|r| r.id == form.room));
        let Some(room) = room else {
            // deleted or undone
            self.room_form = None;
            return;
        };
        let climate = room.climate.clone().unwrap_or_default();
        let (mut rename, mut close) = (false, false);
        let mut choose = None;
        let mut occupancy: Option<bool> = None;
        let mut clear = None;
        egui::Window::new(i18n.t("editor-room-form-title"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 48.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Grid::new("room-form").num_columns(3).show(ui, |ui| {
                    ui.label(i18n.t("editor-room-name"));
                    let r = ui.text_edit_singleline(&mut form.name);
                    rename |= r.lost_focus() && !form.name.trim().is_empty();
                    ui.end_row();
                    let fixed = [
                        (
                            "editor-climate-temperature",
                            &climate.temperature,
                            ClimateSlot::Temperature,
                        ),
                        (
                            "editor-climate-humidity",
                            &climate.humidity,
                            ClimateSlot::Humidity,
                        ),
                        ("editor-climate-co2", &climate.co2, ClimateSlot::Co2),
                    ];
                    for (key, e, slot) in fixed {
                        ui.label(i18n.t(key));
                        ui.label(e.as_ref().map_or("–", |e| e.0.as_ref()));
                        ui.horizontal(|ui| {
                            if ui.button(i18n.t("picker-choose")).clicked() {
                                choose = Some(slot);
                            }
                            if e.is_some() && ui.small_button("×").clicked() {
                                clear = Some(slot);
                            }
                        });
                        ui.end_row();
                    }
                    ui.label(i18n.t("editor-occupancy"));
                    ui.label(room.occupancy.as_ref().map_or("–", |e| e.0.as_ref()));
                    ui.horizontal(|ui| {
                        if ui.button(i18n.t("picker-choose")).clicked() {
                            occupancy = Some(true);
                        }
                        if room.occupancy.is_some() && ui.small_button("×").clicked() {
                            occupancy = Some(false);
                        }
                    });
                    ui.end_row();
                    for (i, e) in climate.values.iter().enumerate() {
                        ui.label(i18n.t("editor-climate-value"));
                        ui.label(e.0.as_ref());
                        if ui.small_button("×").clicked() {
                            clear = Some(ClimateSlot::Value(i));
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(i18n.t("editor-climate-add-value")).clicked() {
                        choose = Some(ClimateSlot::Value(climate.values.len()));
                    }
                    close = ui.button(i18n.t("editor-ok")).clicked();
                });
            });
        if rename && form.name.trim() != room.name {
            self.pending.push(EditCommand::RenameRoom {
                floor: form.floor.clone(),
                room: form.room.clone(),
                name: form.name.trim().to_owned(),
            });
        }
        if let Some(slot) = clear {
            self.clear_climate(slot);
        }
        match occupancy {
            Some(true) => self.choose_occupancy(),
            Some(false) => self.clear_occupancy(),
            None => {}
        }
        if let Some(slot) = choose {
            self.choose_climate(slot);
        }
        if close {
            self.room_form = None;
        }
    }
}
