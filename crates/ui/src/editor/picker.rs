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
    device_class.or_else(|| match unit? {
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
        Target::Object(ObjectKind::Camera) => domain == "camera",
        Target::Object(ObjectKind::Vacuum) => domain == "vacuum",
        // a washer is often a smart plug or the appliance's own status sensor
        Target::Object(ObjectKind::Appliance(_)) => {
            matches!(domain, "sensor" | "switch" | "binary_sensor")
        }
        Target::Object(
            ObjectKind::Box | ObjectKind::Cylinder | ObjectKind::Server | ObjectKind::Stairs,
        ) => false,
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
        // evaluate `suggest` once per item (review M1)
        for i in all {
            if suggest(&items[i]) {
                s.suggested.push(i);
            } else {
                s.other.push(i);
            }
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
                let device = e.device.as_deref().map(str::to_lowercase);
                let area = e.area.as_deref().map(str::to_lowercase);
                let object_id = id.split_once('.').map_or(id.as_str(), |(_, o)| o);
                let rank = if id.starts_with(&q) || object_id.starts_with(&q) {
                    0
                } else if name.starts_with(&q)
                    || device.as_deref().is_some_and(|d| d.starts_with(&q))
                    || area.as_deref().is_some_and(|a| a.starts_with(&q))
                {
                    1
                } else if id.contains(&q)
                    || name.contains(&q)
                    || device.as_deref().is_some_and(|d| d.contains(&q))
                    || area.as_deref().is_some_and(|a| a.contains(&q))
                    || e.platform.as_deref().is_some_and(|p| {
                        p.to_lowercase().contains(&q)
                            || integration_label(p).to_lowercase().contains(&q)
                    })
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

/// The picker row's first-line title: the real device + entity name (e.g.
/// `Großes Fenster · Tür` when HA's `original_name` is just `Tür`, without repeating
/// the device name if the entity name already includes it; F12).
pub fn row_title(e: &EntityInfo) -> String {
    let name = e.name.trim();
    if let Some(dev) = e.device.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        if name.is_empty() || name.eq_ignore_ascii_case(dev) {
            return dev.to_owned();
        }
        if name.to_lowercase().contains(&dev.to_lowercase()) {
            return name.to_owned();
        }
        return format!("{dev} · {name}");
    }
    name.to_owned()
}

/// The picker row's first-line right-hand metadata: HA room/area and integration
/// (`Schlafzimmer · Matter`; F12).
pub fn row_meta(e: &EntityInfo) -> String {
    let mut parts = Vec::with_capacity(2);
    if let Some(a) = e.area.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        parts.push(a.to_owned());
    }
    if let Some(p) = e.platform.as_deref().filter(|p| !p.is_empty()) {
        parts.push(integration_label(p));
    }
    parts.join(" · ")
}

/// The picker row's second line: the technical entity id (`binary_sensor.…`; F12).
pub fn row_subtitle(e: &EntityInfo) -> String {
    e.id.id.as_str().to_owned()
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
            .no_scroll()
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
                                        let title = row_title(e);
                                        let meta = row_meta(e);
                                        let sub = row_subtitle(e);
                                        if crate::ds::nav::palette::result_row_two_line_meta(
                                            ui,
                                            Some(domain_icon(e.id.domain())),
                                            &title,
                                            &meta,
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

/// The picker's content width (F3/F12: wide enough for `device · name`, room + integration
/// on line 1 and the entity id on line 2; capped to the screen by the dialog).
pub const PICKER_W: f32 = 840.0;
/// Rows the list shows at least, unless there are fewer results (F3).
pub const MIN_ROWS: usize = 8;
const ROW_GAP: f32 = 2.0;
/// Vertical chrome of the picker dialog (header, search field, margins; review M6).
const PICKER_CHROME_H: f32 = 220.0;

/// The list's minimum and maximum height: [`MIN_ROWS`] rows (or all results when fewer),
/// never taller than the screen leaves room for. Given explicitly, so the list never
/// shrinks to the height of a short result after the search is cleared (F3: the dialog's
/// area remembered the smaller size).
fn list_heights(s: &Sections, ctx: &egui::Context, t: &crate::ds::Tokens) -> (f32, f32) {
    let row = t.touch(crate::ds::nav::palette::TWO_LINE_ROW_H) + ROW_GAP;
    // count only headers that will actually be painted (review M7)
    let header_count = u8::from(!s.suggested.is_empty())
        + u8::from(!s.suggested.is_empty() && !s.other.is_empty());
    let headers = f32::from(header_count) * (t.size.eyebrow + 8.0 + t.space[1]);
    // the "none" row and the results
    let rows = (s.len() + 1).min(MIN_ROWS) as f32;
    let room = (ctx.content_rect().height() - PICKER_CHROME_H).max(row);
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
/// The prefix of a deviceless HydroNode station (MQTT entities without a device, review M10).
pub const HYDRONODE_PREFIX: &str = "hydronode:";

/// Whether these device classes make a weather station (F5).
fn weather_like(classes: &[&str]) -> bool {
    let has = |c: &str| classes.contains(&c);
    has("temperature")
        && has("humidity")
        && (has("pressure") || has("atmospheric_pressure") || has("wind_speed"))
}

/// The `<station>_` object-id prefix of a HydroNode incident sensor, if `id` is one.
fn hydronode_station_prefix(id: &str) -> Option<&str> {
    let obj = id.split_once('.').map_or(id, |(_, o)| o);
    obj.strip_suffix("incidents_open")
        .filter(|p| p.ends_with('_') && p.len() > 1)
}

/// Whether an entity's object id starts with any HydroNode `<station>_` prefix.
fn matches_hydronode_prefix(id: &str, prefixes: &[&str]) -> bool {
    let obj = id.split_once('.').map_or(id, |(_, o)| o);
    prefixes.iter().any(|p| obj.starts_with(p))
}

/// Whether an entity directly identifies a HydroNode station (F5; the add-on and its
/// library stay untouched, so this reads only what HA reports).
fn hydronode_entity(e: &EntityInfo) -> bool {
    e.platform
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("hydronode"))
        || hydronode_station_prefix(e.id.id.as_str()).is_some()
}

/// Every HydroNode `<station>_` prefix present in `list` (review M10: MQTT sibling devices).
fn hydronode_prefixes(list: &[EntityInfo]) -> Vec<&str> {
    let mut prefixes: Vec<&str> = list
        .iter()
        .filter_map(|e| hydronode_station_prefix(e.id.id.as_str()))
        .collect();
    prefixes.sort_unstable();
    prefixes.dedup();
    prefixes
}

/// The station form's choices (F5): HydroNode stations first, then weather stations
/// (devices with weather values and `weather.*` entities without a device), then every
/// other device; by name inside each group. `device_class` reads an entity's class (from
/// the replica). Groups entities by device once in O(n) (review M1).
pub fn station_choices<'a>(
    list: &[EntityInfo],
    device_class: &dyn Fn(&EntityRef) -> Option<&'a str>,
) -> Vec<StationChoice> {
    use std::collections::HashMap;
    let hn_prefixes = hydronode_prefixes(list);
    let mut by_device: HashMap<&str, (&str, Vec<&EntityInfo>)> = HashMap::new();
    let mut deviceless_hn: HashMap<&str, Vec<&EntityInfo>> = HashMap::new();
    for e in list {
        if let Some(d) = e.device_id.as_deref() {
            let entry = by_device
                .entry(d)
                .or_insert_with(|| (e.device.as_deref().unwrap_or(d), Vec::new()));
            entry.1.push(e);
        } else if let Some(p) = hn_prefixes.iter().copied().find(|p| {
            let s = e.id.id.as_str();
            let obj = s.split_once('.').map_or(s, |(_, o)| o);
            obj.starts_with(p)
        }) {
            deviceless_hn.entry(p).or_default().push(e);
        }
    }
    let mut out: Vec<StationChoice> = Vec::with_capacity(by_device.len() + deviceless_hn.len());
    for (id, (name, of)) in by_device {
        let classes: Vec<&str> = of.iter().filter_map(|e| device_class(&e.id)).collect();
        let group = if of.iter().any(|e| {
            hydronode_entity(e) || matches_hydronode_prefix(e.id.id.as_str(), &hn_prefixes)
        }) {
            StationGroup::HydroNode
        } else if of.iter().any(|e| e.id.domain() == "weather") || weather_like(&classes) {
            StationGroup::Weather
        } else {
            StationGroup::Other
        };
        out.push(StationChoice {
            platform: of.iter().find_map(|e| e.platform.clone()),
            count: of.len(),
            id: id.into(),
            name: name.into(),
            group,
        });
    }
    // deviceless HydroNode entities (e.g. MQTT without device registry, review M10)
    for (prefix, of) in deviceless_hn {
        if of.iter().any(|e| hydronode_entity(e)) {
            let station = prefix.trim_end_matches('_');
            out.push(StationChoice {
                id: format!("{HYDRONODE_PREFIX}{prefix}").into(),
                name: integration_label(station).into(),
                group: StationGroup::HydroNode,
                platform: of.iter().find_map(|e| e.platform.clone()),
                count: of.len(),
            });
        }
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
    out.sort_by(|a, b| (a.group, &a.name, &a.id).cmp(&(b.group, &b.name, &b.id)));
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
/// it that is not a diagnostic or config entity, not hidden, and — for HydroNode stations
/// only (review M10) — not one of HydroNode's incident or analysis entities (its profile
/// shows those); in [`station_rank`] order.
pub fn station_values<'a>(
    list: &[EntityInfo],
    entities: &[EntityRef],
    device_class: &dyn Fn(&EntityRef) -> Option<&'a str>,
) -> Vec<EntityRef> {
    use std::collections::HashMap;
    let by_id: HashMap<&EntityRef, &EntityInfo> = list.iter().map(|i| (&i.id, i)).collect();
    let hn_prefixes = hydronode_prefixes(list);
    let is_hydronode = entities.iter().any(|e| {
        by_id.get(e).is_some_and(|i| hydronode_entity(i))
            || matches_hydronode_prefix(e.id.as_str(), &hn_prefixes)
    });
    let mut v: Vec<(u8, &EntityRef)> = entities
        .iter()
        .filter(|e| matches!(e.domain(), "sensor" | "weather"))
        .filter(|e| {
            if !is_hydronode {
                return true;
            }
            let id = e.id.as_str();
            !(id.ends_with("_incidents_open") || id.ends_with("_analysis"))
        })
        .filter(|e| {
            by_id
                .get(e)
                .is_none_or(|i| i.category.is_none() && !i.hidden)
        })
        .map(|e| (station_rank(device_class(e)), e))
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
            area: None,
        }
    }

    /// P8.G.4 & F12: the Alexa twin of a Sonos speaker ranks after the Sonos player for the
    /// same query, the integration sits in line-1 metadata and the entity id on line 2.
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
        assert_eq!(row_meta(&items[0]), "Alexa Devices");
        assert_eq!(
            row_subtitle(&items[0]),
            "media_player.living_room_speaker_echo"
        );
    }

    /// F12: Matter-style sensors where HA's `original_name` is just "Tür" and the real name
    /// sits on the device show `device · name` on line 1, `area · integration` at the right
    /// of line 1, and the cryptic entity id alone on line 2; search matches area and platform.
    #[test]
    fn picker_combines_device_name_shows_area_and_searches_by_room() {
        let mut bed = info("binary_sensor.myggbett_tur", "Tür", Some("matter"));
        bed.device = Some("Großes Fenster".into());
        bed.area = Some("Schlafzimmer".into());

        let mut living = info("binary_sensor.wohn_gross_tur", "Tür", Some("matter"));
        living.device = Some("Großes Fenster".into());
        living.area = Some("Wohnzimmer".into());

        // entity name already includes the device name: do not repeat it
        let mut no_dup = info("light.couch_spot", "Couch Spot", Some("matter"));
        no_dup.device = Some("Couch Spot".into());
        no_dup.area = Some("Wohnzimmer".into());

        assert_eq!(row_title(&bed), "Großes Fenster · Tür");
        assert_eq!(row_meta(&bed), "Schlafzimmer · Matter");
        assert_eq!(row_subtitle(&bed), "binary_sensor.myggbett_tur");
        assert_eq!(row_title(&no_dup), "Couch Spot");
        assert_eq!(row_meta(&no_dup), "Wohnzimmer · Matter");

        let items = [bed, living, no_dup];
        let all = |_: &str| true;
        assert_eq!(EntityPicker::filter(&items, "Schlafzimmer", &all), [0]);
        assert_eq!(EntityPicker::filter(&items, "Wohnzimmer", &all), [1, 2]);
        assert_eq!(EntityPicker::filter(&items, "Großes Fenster", &all), [0, 1]);
        assert_eq!(EntityPicker::filter(&items, "Matter", &all), [0, 1, 2]);
    }
}
