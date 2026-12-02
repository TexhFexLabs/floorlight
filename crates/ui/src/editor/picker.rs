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
        // a voice assistant's twin of a speaker goes after the real players (P8.G.4)
        ranked.sort_by_key(|&(rank, i)| (rank, is_voice_twin(&items[i]), i));
        ranked.truncate(MAX_RESULTS);
        ranked.into_iter().map(|(_, i)| i).collect()
    }
}

/// Integrations whose `media_player` is a voice assistant inside a speaker (Alexa in a
/// Sonos), not the speaker's player: it cannot resume, seek or set the sound (P8.G.4).
const VOICE_TWINS: [&str; 3] = ["alexa_devices", "alexamedia", "google_assistant_sdk"];

fn is_voice_twin(e: &EntityInfo) -> bool {
    e.id.domain() == "media_player"
        && e.platform
            .as_deref()
            .is_some_and(|p| VOICE_TWINS.contains(&p))
}

/// An integration's domain as a name: `alexa_devices` → `Alexa Devices`.
pub fn integration_label(platform: &str) -> String {
    platform
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The picker row's second line: the entity id, the device and the integration.
pub fn row_subtitle(e: &EntityInfo) -> String {
    let mut s = e.id.id.as_str().to_owned();
    for part in [
        e.device.as_deref().map(str::to_owned),
        e.platform.as_deref().map(integration_label),
    ]
    .into_iter()
    .flatten()
    {
        s.push_str(" · ");
        s.push_str(&part);
    }
    s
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
        let title = i18n.t("picker-title");
        crate::ds::surfaces::Dialog::new("entity-picker", &title)
            .width(460.0)
            .open(&mut open)
            .show(ctx, |ui| {
                let t = crate::ds::tokens(ui.ctx());
                let search = i18n.t("picker-search");
                crate::ds::widgets::TextField::new(&mut p.query)
                    .id(egui::Id::unique("picker-query"))
                    .placeholder(&search)
                    .show(ui)
                    .request_focus();
                match list {
                    // a viewer or controller never gets the list: say so (P5.F.5)
                    None if refused => {
                        ui.label(crate::ds::text::small(i18n.t("list-admin-only"), &t));
                    }
                    None => {
                        ui.label(crate::ds::text::small(i18n.t("picker-loading"), &t));
                    }
                    Some((source, items)) => {
                        if source == floorlight_protocol::ListSource::States {
                            ui.label(crate::ds::text::small(i18n.t("picker-fallback"), &t));
                        }
                        let accepted = accepts(&p.target);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let none = i18n.t("picker-none");
                                if crate::ds::nav::palette::result_row(
                                    ui,
                                    Some(crate::ds::icon::Icon::X),
                                    &none,
                                    "",
                                    false,
                                    &t,
                                )
                                .clicked()
                                {
                                    chosen = Some(None);
                                }
                                for i in EntityPicker::filter(items, &p.query, &*accepted) {
                                    let e = &items[i];
                                    let sub = row_subtitle(e);
                                    if crate::ds::nav::palette::result_row(
                                        ui,
                                        Some(domain_icon(e.id.domain())),
                                        &e.name,
                                        &sub,
                                        false,
                                        &t,
                                    )
                                    .clicked()
                                    {
                                        chosen = Some(Some(Entity::from_ref(&e.id)));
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

/// The icon of an entity's domain in the picker.
fn domain_icon(domain: &str) -> crate::ds::icon::Icon {
    use crate::ds::icon::Icon;
    match domain {
        "light" => Icon::Lightbulb,
        "switch" | "input_boolean" => Icon::Power,
        "sensor" => Icon::Activity,
        "binary_sensor" => Icon::CircleCheck,
        "media_player" | "remote" => Icon::Tv,
        "climate" => Icon::Thermometer,
        "cover" => Icon::Blinds,
        "fan" => Icon::Fan,
        "weather" => Icon::Sun,
        _ => Icon::Link,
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

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

    fn info(id: &str, name: &str, platform: Option<&str>) -> EntityInfo {
        EntityInfo {
            id: EntityRef::new(SourceId(0), id),
            name: name.into(),
            device: None,
            device_id: None,
            platform: platform.map(Into::into),
            category: None,
            hidden: false,
        }
    }

    /// P8.G.4: the Alexa twin of a Sonos speaker ranks after the Sonos player for the
    /// same query, and the integration is named in the row.
    #[test]
    fn voice_twin_ranks_after_the_player() {
        let items = [
            info(
                "media_player.living_room_speaker_echo",
                "Living room speaker (Echo)",
                Some("alexa_devices"),
            ),
            info(
                "media_player.living_room",
                "Living room speaker",
                Some("sonos"),
            ),
        ];
        let all = |_: &str| true;
        assert_eq!(EntityPicker::filter(&items, "living", &all), [1, 0]);
        assert_eq!(EntityPicker::filter(&items, "", &all), [1, 0]);
        assert_eq!(integration_label("alexa_devices"), "Alexa Devices");
        assert_eq!(integration_label("sonos"), "Sonos");
        assert_eq!(
            row_subtitle(&items[0]),
            "media_player.living_room_speaker_echo · Alexa Devices"
        );
    }
}
