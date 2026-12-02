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
    /// A room's climate sensor (P4.1.3): numeric sensors only; the slot decides which
    /// sensor type is suggested (review I1).
    Climate(floorlight_house::edit::ClimateSlot),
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
        )) => Box::new(|d| d == "light" || d == "switch"),
        Target::Object(ObjectKind::Sensor(SensorKind::Contact)) | Target::OpeningContact => {
            Box::new(|d| d == "binary_sensor")
        }
        Target::Climate(_) => Box::new(|d| d == "sensor"),
        Target::Remote => Box::new(|d| d == "remote"),
        Target::Occupancy => Box::new(|d| d == "binary_sensor"),
        Target::Object(ObjectKind::Sensor(_)) => {
            Box::new(|d| d == "sensor" || d == "binary_sensor")
        }
        // blocks, presets, servers: anything switchable or displayable except raw sensors
        Target::Object(_) => Box::new(|d| d != "sensor" && d != "binary_sensor"),
    }
}

/// Device classes of a door or window contact (F4: offered for both opening kinds).
const OPENING_CLASSES: [&str; 4] = ["door", "window", "opening", "garage_door"];
/// Device classes of a presence sensor.
const PRESENCE_CLASSES: [&str; 3] = ["motion", "occupancy", "presence"];
/// Device classes of a room climate sensor.
const CLIMATE_CLASSES: [&str; 3] = ["temperature", "humidity", "carbon_dioxide"];

/// The class an entity counts as for the suggestions: its `device_class`, else what its
/// unit says (`°C` → temperature, `%` → humidity, `ppm` → CO₂; review I1).
pub fn class_hint<'a>(device_class: Option<&'a str>, unit: Option<&str>) -> Option<&'a str> {
    device_class.or(match unit? {
        "°C" | "°F" | "K" => Some("temperature"),
        "%" => Some("humidity"),
        "ppm" => Some("carbon_dioxide"),
        _ => None,
    })
}

/// Whether an entity of `domain` with `device_class` (from its state attributes, see
/// [`class_hint`]) fits `target` best, so the picker lists it under "Suggested" first (F4).
pub fn suggests(target: &Target, domain: &str, device_class: Option<&str>) -> bool {
    use floorlight_house::edit::ClimateSlot;
    let class_in = |set: &[&str]| device_class.is_some_and(|c| set.contains(&c));
    match target {
        Target::Climate(ClimateSlot::Temperature) => {
            domain == "sensor" && class_in(&["temperature"])
        }
        Target::Climate(ClimateSlot::Humidity) => domain == "sensor" && class_in(&["humidity"]),
        Target::Climate(ClimateSlot::Co2) => domain == "sensor" && class_in(&["carbon_dioxide"]),
        Target::OpeningContact | Target::Object(ObjectKind::Sensor(SensorKind::Contact)) => {
            domain == "binary_sensor" && class_in(&OPENING_CLASSES)
        }
        Target::Object(ObjectKind::Lamp(_)) => domain == "light" || domain == "switch",
        Target::Climate(ClimateSlot::Value(_))
        | Target::Object(ObjectKind::Sensor(SensorKind::Climate)) => {
            domain == "sensor" && class_in(&CLIMATE_CLASSES)
        }
        Target::Occupancy | Target::Object(ObjectKind::Sensor(SensorKind::Presence)) => {
            domain == "binary_sensor" && class_in(&PRESENCE_CLASSES)
        }
        Target::Object(ObjectKind::Sensor(SensorKind::Station)) => domain == "weather",
        // every sensor would fit: no split (review N4)
        Target::Object(ObjectKind::Sensor(SensorKind::Generic)) => false,
        Target::Remote => domain == "remote",
        Target::Object(ObjectKind::Preset(id)) => match &**id {
            "tv" | "tv_lowboard" | "soundbar" | "subwoofer" => domain == "media_player",
            id if id.starts_with("speaker_") => domain == "media_player",
            "blind" | "garage_door" => domain == "cover",
            "fan" => domain == "fan",
            "lock" => domain == "lock",
            "thermostat" => domain == "climate",
            _ => false,
        },
        Target::Object(ObjectKind::Box | ObjectKind::Cylinder | ObjectKind::Server) => false,
    }
}

/// The picker's results in two parts (F4): what suits the target, then everything else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sections {
    pub suggested: Vec<usize>,
    pub other: Vec<usize>,
}

impl Sections {
    pub fn len(&self) -> usize {
        self.suggested.len() + self.other.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The picker's search.
pub struct EntityPicker;

impl EntityPicker {
    /// [`EntityPicker::filter`] split into the suggested entities and the rest, each part
    /// in the search's ranking; at most [`MAX_RESULTS`] together, suggested ones first.
    pub fn sections(
        items: &[EntityInfo],
        query: &str,
        accepts: &dyn Fn(&str) -> bool,
        suggest: &dyn Fn(&EntityInfo) -> bool,
    ) -> Sections {
        let all = Self::ranked(items, query, accepts);
        let mut s = Sections::default();
        for &i in all.iter().filter(|&&i| suggest(&items[i])) {
            s.suggested.push(i);
        }
        for &i in all.iter().filter(|&&i| !suggest(&items[i])) {
            s.other.push(i);
        }
        s.suggested.truncate(MAX_RESULTS);
        s.other.truncate(MAX_RESULTS - s.suggested.len());
        s
    }

    /// Indices of the matching items, ranked: entity id prefix, name prefix, then any other
    /// match (case-insensitive; the domain is part of the id). At most [`MAX_RESULTS`].
    pub fn filter(items: &[EntityInfo], query: &str, accepts: &dyn Fn(&str) -> bool) -> Vec<usize> {
        let mut all = Self::ranked(items, query, accepts);
        all.truncate(MAX_RESULTS);
        all
    }

    /// Every match, ranked (no limit).
    fn ranked(items: &[EntityInfo], query: &str, accepts: &dyn Fn(&str) -> bool) -> Vec<usize> {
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
        replica: Option<&floorlight_core::Replica>,
    ) {
        use floorlight_house::Entity;
        use floorlight_house::edit::EditCommand;
        let Some(p) = &mut self.picker else {
            return;
        };
        let mut open = true;
        let mut chosen: Option<Option<Entity>> = None;
        let title = i18n.t("picker-title");
        // wide enough for a name and its id · device · integration line (F3); the dialog
        // caps it to the screen
        crate::ds::surfaces::Dialog::new("entity-picker", &title)
            .width(PICKER_W)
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
                        let target = &p.target;
                        let suggest = |e: &EntityInfo| {
                            let class = replica.and_then(|r| device_class(r, &e.id));
                            suggests(target, e.id.domain(), class)
                        };
                        let sections =
                            EntityPicker::sections(items, &p.query, &*accepted, &suggest);
                        let (min_h, max_h) = list_heights(&sections, ctx, &t);
                        egui::ScrollArea::vertical()
                            .id_salt("picker-list")
                            .min_scrolled_height(min_h)
                            .max_height(max_h)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = ROW_GAP;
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
                                let parts = [
                                    ("picker-suggested", &sections.suggested),
                                    ("picker-others", &sections.other),
                                ];
                                let headed = !sections.suggested.is_empty();
                                for (key, part) in parts {
                                    if part.is_empty() {
                                        continue;
                                    }
                                    if headed {
                                        ui.add_space(t.space[1]);
                                        ui.label(crate::ds::text::eyebrow(&i18n.t(key), &t));
                                    }
                                    for &i in part {
                                        let e = &items[i];
                                        let sub = row_subtitle(e);
                                        if crate::ds::nav::palette::result_row_two_line(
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

/// The picker's content width (F3: at least 720 px, capped to the screen by the dialog).
pub const PICKER_W: f32 = 720.0;
/// Rows the list shows at least, unless there are fewer results (F3).
pub const MIN_ROWS: usize = 8;
const ROW_GAP: f32 = 2.0;

/// The list's minimum and maximum height: [`MIN_ROWS`] rows (or all results when fewer),
/// never taller than the screen leaves room for. Given explicitly, so the list never
/// shrinks to the height of a short result after the search is cleared (F3: the dialog's
/// area remembered the smaller size).
fn list_heights(s: &Sections, ctx: &egui::Context, t: &crate::ds::Tokens) -> (f32, f32) {
    let row = t.touch(crate::ds::nav::palette::TWO_LINE_ROW_H) + ROW_GAP;
    let headers = if s.suggested.is_empty() {
        0.0
    } else {
        2.0 * (t.size.eyebrow + 8.0 + t.space[1])
    };
    // the "none" row and the results
    let rows = (s.len() + 1).min(MIN_ROWS) as f32;
    let room = (ctx.content_rect().height() - 260.0).max(row * 3.0);
    let min = (rows * row + headers).min(room);
    (min, room.min(14.0 * row + headers).max(min))
}

/// An entity's `device_class` from its state attributes in the replica.
pub fn device_class<'r>(replica: &'r floorlight_core::Replica, id: &EntityRef) -> Option<&'r str> {
    use floorlight_protocol::{AttrValue, attr};
    let s = replica.view(id)?;
    let text = |k| match attr(&s.attributes, k) {
        Some(AttrValue::Str(c)) => Some(&**c),
        _ => None,
    };
    class_hint(text("device_class"), text("unit_of_measurement"))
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

/// The section of a station choice (F5), in list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StationGroup {
    /// A HydroNode station (its integration, or the entities its profile reads).
    HydroNode,
    /// A `weather.*` entity or a device with temperature, humidity and pressure or wind.
    Weather,
    Other,
}

/// One thing the station form offers: a device, or a `weather.*` entity without one (its
/// id is then `entity:<entity id>`).
#[derive(Clone, Debug, PartialEq)]
pub struct StationChoice {
    pub id: Box<str>,
    pub name: Box<str>,
    pub group: StationGroup,
    /// "4 values · HydroNode" style details: the integration, if known.
    pub platform: Option<Box<str>>,
    /// How many entities it has.
    pub count: usize,
}

/// The prefix of a station choice that is a single `weather.*` entity.
pub const WEATHER_ENTITY: &str = "entity:";

/// Whether these device classes make a weather station (F5).
fn weather_like(classes: &[String]) -> bool {
    let has = |c: &str| classes.iter().any(|x| x == c);
    has("temperature")
        && has("humidity")
        && (has("pressure") || has("atmospheric_pressure") || has("wind_speed"))
}

/// Whether an entity belongs to a HydroNode station (F5; the add-on and its library stay
/// untouched, so this reads only what HA reports).
fn hydronode_entity(e: &EntityInfo) -> bool {
    e.platform
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("hydronode"))
        || e.id.id.as_str().ends_with("_incidents_open")
}

/// The station form's choices (F5): HydroNode stations first, then weather stations
/// (devices with weather values and `weather.*` entities without a device), then every
/// other device; by name inside each group. `device_class` reads an entity's class (from
/// the replica).
pub fn station_choices(
    list: &[EntityInfo],
    device_class: &dyn Fn(&EntityRef) -> Option<String>,
) -> Vec<StationChoice> {
    let mut out: Vec<StationChoice> = Vec::new();
    for (id, name) in station_devices(list) {
        let of: Vec<&EntityInfo> = list
            .iter()
            .filter(|e| e.device_id.as_deref() == Some(&*id))
            .collect();
        let classes: Vec<String> = of.iter().filter_map(|e| device_class(&e.id)).collect();
        let group = if of.iter().any(|e| hydronode_entity(e)) {
            StationGroup::HydroNode
        } else if of.iter().any(|e| e.id.domain() == "weather") || weather_like(&classes) {
            StationGroup::Weather
        } else {
            StationGroup::Other
        };
        out.push(StationChoice {
            platform: of.iter().find_map(|e| e.platform.clone()),
            count: of.len(),
            id,
            name,
            group,
        });
    }
    for e in list
        .iter()
        .filter(|e| e.device_id.is_none() && e.id.domain() == "weather")
    {
        out.push(StationChoice {
            id: format!("{WEATHER_ENTITY}{}", e.id.id.as_str()).into(),
            name: e.name.clone(),
            group: StationGroup::Weather,
            platform: e.platform.clone(),
            count: 1,
        });
    }
    out.sort_by(|a, b| (a.group, &a.name).cmp(&(b.group, &b.name)));
    out
}

/// Where a value goes in a station: temperature, humidity, pressure, wind, rain, light,
/// then the rest (F5).
fn station_rank(class: Option<&str>) -> u8 {
    match class {
        Some("temperature") => 0,
        Some("humidity") => 1,
        Some("pressure" | "atmospheric_pressure") => 2,
        Some("wind_speed") => 3,
        Some("precipitation" | "precipitation_intensity") => 4,
        Some("illuminance" | "irradiance") => 5,
        _ => 6,
    }
}

/// The values a station shows when it is chosen (F5): every `sensor.*` and `weather.*` of
/// it that is not a diagnostic or config entity, not hidden, and not one of HydroNode's
/// incident or analysis entities (its profile shows those); in [`station_rank`] order.
pub fn station_values(
    list: &[EntityInfo],
    entities: &[EntityRef],
    device_class: &dyn Fn(&EntityRef) -> Option<String>,
) -> Vec<EntityRef> {
    let mut v: Vec<(u8, &EntityRef)> = entities
        .iter()
        .filter(|e| matches!(e.domain(), "sensor" | "weather"))
        .filter(|e| {
            let id = e.id.as_str();
            !(id.ends_with("_incidents_open") || id.ends_with("_analysis"))
        })
        .filter(|e| {
            list.iter()
                .find(|i| &i.id == *e)
                .is_none_or(|i| i.category.is_none() && !i.hidden)
        })
        .map(|e| (station_rank(device_class(e).as_deref()), e))
        .collect();
    // stable: inside a rank the entities keep their (name) order
    v.sort_by_key(|(rank, _)| *rank);
    v.into_iter().map(|(_, e)| e.clone()).collect()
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
