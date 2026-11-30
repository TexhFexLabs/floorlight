//! "Bind station" (P4.3.1): a station object shows the values of one HA device (or, when
//! the registry is not allowed, of a manual entity list), chosen and ordered by the user.

use floorlight_house::edit::EditCommand;
use floorlight_house::{Entity, FloorId, ObjectId, StationBinding};
use floorlight_protocol::{EntityInfo, EntityRef, ListSource};

use super::picker::{station_devices, station_entities};
use crate::I18n;

/// The open station form.
#[derive(Clone, Debug, PartialEq)]
pub struct StationForm {
    pub floor: FloorId,
    pub object: ObjectId,
    pub device: Option<Box<str>>,
    /// Every entity of the device (or the manual list).
    pub entities: Vec<EntityRef>,
    /// The values shown, in order.
    pub shown: Vec<EntityRef>,
    /// The manual list's search.
    pub query: String,
}

fn refs(list: &[Entity]) -> Vec<EntityRef> {
    list.iter().map(Entity::to_ref).collect()
}

impl StationForm {
    pub fn new(floor: FloorId, object: ObjectId, current: Option<StationBinding>) -> Self {
        let b = current.unwrap_or_default();
        Self {
            floor,
            object,
            device: b.device.clone(),
            entities: refs(&b.entities),
            shown: refs(&b.shown),
            query: String::new(),
        }
    }

    /// Binds every entity of `device_id`; shown values not on the device are dropped.
    pub fn choose_device(&mut self, list: &[EntityInfo], device_id: &str) {
        self.device = Some(device_id.into());
        self.entities = station_entities(list, device_id);
        let entities = &self.entities;
        self.shown.retain(|e| entities.contains(e));
    }

    /// Shows `id` (appended) or stops showing it. In the manual list it is also added to or
    /// removed from the entities.
    pub fn toggle_shown(&mut self, id: &EntityRef) {
        if let Some(i) = self.shown.iter().position(|e| e == id) {
            self.shown.remove(i);
            if self.device.is_none() {
                self.entities.retain(|e| e != id);
            }
        } else {
            self.shown.push(id.clone());
            if !self.entities.contains(id) {
                self.entities.push(id.clone());
            }
        }
    }

    pub fn move_up(&mut self, i: usize) {
        if i > 0 && i < self.shown.len() {
            self.shown.swap(i - 1, i);
        }
    }

    /// The edit that stores the binding.
    pub fn command(&self) -> EditCommand {
        let ent = |l: &[EntityRef]| l.iter().map(Entity::from_ref).collect();
        EditCommand::SetStation {
            floor: self.floor.clone(),
            id: self.object.clone(),
            binding: Some(StationBinding {
                device: self.device.clone(),
                entities: ent(&self.entities),
                shown: ent(&self.shown),
                profile: None,
            }),
        }
    }
}

impl super::Editor {
    /// Opens the form for a station object.
    pub fn open_station_form(
        &mut self,
        floor: FloorId,
        object: ObjectId,
        current: Option<StationBinding>,
    ) {
        self.station_form = Some(StationForm::new(floor, object, current));
    }

    /// Draws the station form; OK queues the edit.
    pub fn show_station_form(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        list: Option<(ListSource, &[EntityInfo])>,
    ) {
        let Some(form) = &mut self.station_form else {
            return;
        };
        let (mut ok, mut cancel) = (false, false);
        let mut toggle = None;
        let mut up = None;
        let mut device = None;
        egui::Window::new(i18n.t("station-title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                match list {
                    None => {
                        ui.label(i18n.t("picker-loading"));
                    }
                    Some((source, items)) => {
                        let devices = station_devices(items);
                        if source == ListSource::Registry && !devices.is_empty() {
                            let current = form
                                .device
                                .as_ref()
                                .and_then(|d| devices.iter().find(|(id, _)| id == d))
                                .map_or("–", |(_, n)| &**n);
                            egui::ComboBox::from_label(i18n.t("station-device"))
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    for (id, name) in &devices {
                                        if ui
                                            .selectable_label(
                                                form.device.as_ref() == Some(id),
                                                &**name,
                                            )
                                            .clicked()
                                        {
                                            device = Some(id.clone());
                                        }
                                    }
                                });
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for e in &form.entities {
                                        let name = items
                                            .iter()
                                            .find(|i| &i.id == e)
                                            .map_or(e.id.as_str(), |i| &*i.name);
                                        let mut on = form.shown.contains(e);
                                        if ui.checkbox(&mut on, name).changed() {
                                            toggle = Some(e.clone());
                                        }
                                    }
                                });
                        } else {
                            // no registry: pick the entities by hand
                            ui.label(i18n.t("station-manual"));
                            ui.text_edit_singleline(&mut form.query);
                            let q = form.query.to_lowercase();
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for i in items.iter().filter(|i| {
                                        matches!(
                                            i.id.domain(),
                                            "sensor" | "binary_sensor" | "weather"
                                        ) && (q.is_empty()
                                            || i.id.id.as_str().contains(&q)
                                            || i.name.to_lowercase().contains(&q))
                                    }) {
                                        let mut on = form.shown.contains(&i.id);
                                        if ui.checkbox(&mut on, &*i.name).changed() {
                                            toggle = Some(i.id.clone());
                                        }
                                    }
                                });
                        }
                    }
                }
                ui.separator();
                ui.label(i18n.t("station-order"));
                for (i, e) in form.shown.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let r = ui.add_enabled_ui(i > 0, |ui| {
                            crate::ds::icon::button(
                                ui,
                                crate::ds::icon::Icon::ArrowUp,
                                egui::vec2(28.0, 28.0),
                            )
                        });
                        if r.inner.clicked() {
                            up = Some(i);
                        }
                        ui.label(e.id.as_str());
                    });
                }
                ui.horizontal(|ui| {
                    ok = ui.button(i18n.t("editor-ok")).clicked();
                    cancel = ui.button(i18n.t("editor-cancel")).clicked();
                });
            });
        if let (Some(d), Some((_, items))) = (device, list) {
            form.choose_device(items, &d);
        }
        if let Some(e) = toggle {
            form.toggle_shown(&e);
        }
        if let Some(i) = up {
            form.move_up(i);
        }
        if ok {
            let cmd = form.command();
            self.pending.push(cmd);
            self.station_form = None;
        } else if cancel {
            self.station_form = None;
        }
    }
}
