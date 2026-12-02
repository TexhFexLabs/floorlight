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
    /// Where the Outdoors switch was drawn (tests click it).
    pub outdoor_rect: Option<egui::Rect>,
}

impl super::Editor {
    /// Opens the picker for one of the room's climate sensors.
    pub fn choose_climate(&mut self, slot: ClimateSlot) {
        let Some(f) = &self.room_form else { return };
        let (floor, assign) = (
            f.floor.clone(),
            EntityTarget::RoomClimate(f.room.clone(), slot),
        );
        self.open_picker(floor, assign, Target::Climate(slot));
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

    /// Draws the room form (in the inspector); changes are queued in `pending`.
    pub fn show_room_form(&mut self, ui: &mut egui::Ui, i18n: &I18n, house: &House) {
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
        let mut outdoor = room.outdoor;
        let mut choose = None;
        let mut occupancy: Option<bool> = None;
        let mut clear = None;
        let t = crate::ds::tokens(ui.ctx());
        ui.label(crate::ds::text::eyebrow(
            &i18n.t("editor-room-form-title"),
            &t,
        ));
        {
            use super::form;
            let choose_l = i18n.t("picker-choose");
            let clear_l = i18n.t("editor-clear");
            ui.label(crate::ds::text::body(i18n.t("editor-room-name"), &t).color(t.dim));
            let r = crate::ds::widgets::TextField::new(&mut form.name).show(ui);
            rename |= r.lost_focus() && !form.name.trim().is_empty();
            // an outdoor area: no roof, its own floor colour, counted apart (P9.4)
            form::row(ui, &t, &i18n.t("editor-outdoor"), |ui| {
                let r = crate::ds::widgets::Switch::new(&mut outdoor).show(ui);
                form.outdoor_rect = Some(r.rect);
            });
            crate::ds::surfaces::Section::separator(ui);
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
                let (c, x) = form::entity_slot(
                    ui,
                    &t,
                    &i18n.t(key),
                    e.as_ref().map(|e| e.0.as_ref()),
                    &choose_l,
                    &clear_l,
                );
                if c {
                    choose = Some(slot);
                }
                if x {
                    clear = Some(slot);
                }
            }
            let (c, x) = form::entity_slot(
                ui,
                &t,
                &i18n.t("editor-occupancy"),
                room.occupancy.as_ref().map(|e| e.0.as_ref()),
                &choose_l,
                &clear_l,
            );
            if c {
                occupancy = Some(true);
            } else if x {
                occupancy = Some(false);
            }
            for (i, e) in climate.values.iter().enumerate() {
                let (_, x) = form::entity_slot(
                    ui,
                    &t,
                    &i18n.t("editor-climate-value"),
                    Some(e.0.as_ref()),
                    "",
                    &clear_l,
                );
                if x {
                    clear = Some(ClimateSlot::Value(i));
                }
            }
            ui.add_space(t.space[1]);
            ui.horizontal(|ui| {
                if form::action(
                    ui,
                    &i18n.t("editor-climate-add-value"),
                    crate::ds::widgets::ButtonKind::Secondary,
                ) {
                    choose = Some(ClimateSlot::Value(climate.values.len()));
                }
                close = form::action(
                    ui,
                    &i18n.t("editor-ok"),
                    crate::ds::widgets::ButtonKind::Primary,
                );
            });
        }
        if rename && form.name.trim() != room.name {
            self.pending.push(EditCommand::RenameRoom {
                floor: form.floor.clone(),
                room: form.room.clone(),
                name: form.name.trim().to_owned(),
            });
        }
        if outdoor != room.outdoor {
            self.pending.push(EditCommand::SetOutdoor {
                floor: form.floor.clone(),
                room: form.room.clone(),
                outdoor,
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
