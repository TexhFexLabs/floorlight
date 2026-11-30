//! The entity picker (P2.2.7): search by friendly name, entity id and domain, filtered to
//! the domains the target accepts; prefix matches first.

use floorlight_house::{LampKind, ObjectKind, SensorKind};
use floorlight_protocol::{EntityInfo, EntityRef};

/// The most results shown.
pub const MAX_RESULTS: usize = 50;

/// What the picker assigns to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Object(ObjectKind),
    OpeningContact,
    /// A room's climate sensor (P4.1.3): numeric sensors only.
    Climate,
    /// A media player object's remote (P4.2.3).
    Remote,
    /// A room's occupancy sensor (P7.3.2): binary sensors only.
    Occupancy,
}

/// The domains a target accepts.
pub fn accepts(target: &Target) -> Box<dyn Fn(&str) -> bool> {
    match target {
        Target::Object(ObjectKind::Lamp(
            LampKind::Ceiling
            | LampKind::Pendant
            | LampKind::FloorLamp
            | LampKind::TableLamp
            | LampKind::Spot
            | LampKind::LedStrip
            | LampKind::Generic,
        )) => Box::new(|d| d == "light"),
        Target::Object(ObjectKind::Sensor(SensorKind::Contact)) | Target::OpeningContact => {
            Box::new(|d| d == "binary_sensor")
        }
        Target::Climate => Box::new(|d| d == "sensor"),
        Target::Remote => Box::new(|d| d == "remote"),
        Target::Occupancy => Box::new(|d| d == "binary_sensor"),
        Target::Object(ObjectKind::Sensor(_)) => {
            Box::new(|d| d == "sensor" || d == "binary_sensor")
        }
        // blocks, presets, servers: anything switchable or displayable except raw sensors
        Target::Object(_) => Box::new(|d| d != "sensor" && d != "binary_sensor"),
    }
}

/// The picker's search.
pub struct EntityPicker;

impl EntityPicker {
    /// Indices of the matching items, ranked: entity id prefix, name prefix, then any other
    /// match (case-insensitive; the domain is part of the id). At most [`MAX_RESULTS`].
    pub fn filter(items: &[EntityInfo], query: &str, accepts: &dyn Fn(&str) -> bool) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        let mut ranked: Vec<(u8, usize)> = items
            .iter()
            .enumerate()
            .filter(|(_, e)| accepts(e.id.domain()))
            .filter_map(|(i, e)| {
                if q.is_empty() {
                    return Some((0, i));
                }
                let id = e.id.id.as_str().to_lowercase();
                let name = e.name.to_lowercase();
                let object_id = id.split_once('.').map_or(id.as_str(), |(_, o)| o);
                let rank = if id.starts_with(&q) || object_id.starts_with(&q) {
                    0
                } else if name.starts_with(&q) {
                    1
                } else if id.contains(&q)
                    || name.contains(&q)
                    || e.device
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(&q))
                {
                    2
                } else {
                    return None;
                };
                Some((rank, i))
            })
            .collect();
        ranked.sort_by_key(|&(rank, i)| (rank, i));
        ranked.truncate(MAX_RESULTS);
        ranked.into_iter().map(|(_, i)| i).collect()
    }
}

/// An open picker.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerState {
    pub floor: floorlight_house::FloorId,
    pub assign: floorlight_house::edit::EntityTarget,
    pub target: Target,
    pub query: String,
}

impl super::Editor {
    /// Opens the picker for an object's entity or an opening's contact.
    pub fn open_picker(
        &mut self,
        floor: floorlight_house::FloorId,
        assign: floorlight_house::edit::EntityTarget,
        target: Target,
    ) {
        self.picker = Some(PickerState {
            floor,
            assign,
            target,
            query: String::new(),
        });
    }

    /// The picker window; a choice queues a `SetEntity`.
    pub fn show_picker(
        &mut self,
        ctx: &egui::Context,
        i18n: &crate::I18n,
        list: Option<(floorlight_protocol::ListSource, &[EntityInfo])>,
        refused: bool,
    ) {
        use floorlight_house::Entity;
        use floorlight_house::edit::EditCommand;
        let Some(p) = &mut self.picker else {
            return;
        };
        let mut open = true;
        let mut chosen: Option<Option<Entity>> = None;
        egui::Window::new(i18n.t("picker-title"))
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.add(egui::TextEdit::singleline(&mut p.query).hint_text(i18n.t("picker-search")))
                    .request_focus();
                match list {
                    // a viewer or controller never gets the list: say so (P5.F.5)
                    None if refused => {
                        ui.label(i18n.t("list-admin-only"));
                    }
                    None => {
                        ui.label(i18n.t("picker-loading"));
                    }
                    Some((source, items)) => {
                        if source == floorlight_protocol::ListSource::States {
                            ui.weak(i18n.t("picker-fallback"));
                        }
                        let accepted = accepts(&p.target);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                if ui.selectable_label(false, i18n.t("picker-none")).clicked() {
                                    chosen = Some(None);
                                }
                                for i in EntityPicker::filter(items, &p.query, &*accepted) {
                                    let e = &items[i];
                                    let label = match &e.device {
                                        Some(d) => {
                                            format!("{} — {} ({})", e.name, e.id.id.as_str(), d)
                                        }
                                        None => format!("{} — {}", e.name, e.id.id.as_str()),
                                    };
                                    if ui.selectable_label(false, label).clicked() {
                                        chosen = Some(Some(Entity(e.id.id.as_str().into())));
                                    }
                                }
                            });
                    }
                }
            });
        if let Some(entity) = chosen {
            let p = self.picker.take().expect("open");
            self.opening_form = None;
            self.pending.push(EditCommand::SetEntity {
                floor: p.floor,
                target: p.assign,
                entity,
            });
        } else if !open {
            self.picker = None;
        }
    }
}

/// The devices in a registry list (id, name), sorted by name. Empty for the state-list
/// fallback, which has no device ids: the station form then offers a manual list (P4.3.1).
pub fn station_devices(list: &[EntityInfo]) -> Vec<(Box<str>, Box<str>)> {
    let mut out: Vec<(Box<str>, Box<str>)> = Vec::new();
    for e in list {
        if let Some(d) = &e.device_id
            && !out.iter().any(|(id, _)| id == d)
        {
            let name = e.device.clone().unwrap_or_else(|| d.clone());
            out.push((d.clone(), name));
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// Every entity of device `device_id`, sorted by name.
pub fn station_entities(list: &[EntityInfo], device_id: &str) -> Vec<EntityRef> {
    let mut of: Vec<&EntityInfo> = list
        .iter()
        .filter(|e| e.device_id.as_deref() == Some(device_id))
        .collect();
    of.sort_by(|a, b| a.name.cmp(&b.name));
    of.into_iter().map(|e| e.id.clone()).collect()
}
