//! Heatmap sources beyond temperature, humidity and CO₂ (1.3, ADR 0067): room power, any
//! numeric sensor bound to a room (the room form's values, sensor objects inside it) and
//! placed point sensors (`Measurement.entity`, e.g. ESPHome `wifi_signal`), interpolated
//! into the per-floor scalar field. Pure view-models plus a small state like
//! [`crate::heat::HeatState`]; the field changes only when a bound value changes.

use floorlight_core::{EntityKey, Replica};
use floorlight_house::{House, ObjectKind, SensorKind};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};
use floorlight_render::heat::{HeatField, HeatValue};
use glam::Vec2;

use crate::app::redraw::{Class, RedrawPolicy, Vis};
use crate::overlay::format::{ValueKind, kind_of, numeric};

/// What a heatmap shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeatSource {
    /// Temperature, humidity or CO₂: room sensors plus point sensors of that kind.
    Builtin(HeatValue),
    /// Each room's power (its meter, else the sum of its objects).
    Power,
    /// Numeric sensors of one kind: the [`sensor_key`] (device class or `unit:<unit>`).
    /// Shared, so the device prefs that keep it copy without allocating (E1).
    Sensor(std::sync::Arc<str>),
}

impl HeatSource {
    /// The stored spelling of an extra source (owner decision E1): `power` or
    /// `sensor:<key>`. `None` for a built-in value (stored by its own name) and for a key
    /// the `k=v;k=v` storage cannot carry.
    pub fn as_pref(&self) -> Option<String> {
        match self {
            Self::Builtin(_) => None,
            Self::Power => Some("power".into()),
            Self::Sensor(key) if key.is_empty() || key.contains([';', '=']) => None,
            Self::Sensor(key) => Some(format!("sensor:{key}")),
        }
    }

    /// The inverse of [`HeatSource::as_pref`].
    pub fn parse_pref(s: &str) -> Option<Self> {
        match s {
            "power" => Some(Self::Power),
            _ => {
                let key = s.strip_prefix("sensor:")?;
                (!key.is_empty() && !key.contains([';', '='])).then(|| Self::Sensor(key.into()))
            }
        }
    }
}

/// Where a room's value comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum RoomFeed {
    Entity(EntityRef),
    Power,
}

/// Everything one source needs: the rooms and points that feed it and its scale.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatPlan {
    pub source: HeatSource,
    /// (floor, room index, feed).
    pub rooms: Vec<(usize, usize, RoomFeed)>,
    /// (floor, floor point, sensor).
    pub points: Vec<(usize, Vec2, EntityRef)>,
    /// The unit for the legend (may be empty).
    pub unit: Box<str>,
}

/// A source the heatmap menu can offer, with how many rooms and points feed it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceEntry {
    pub source: HeatSource,
    pub rooms: usize,
    pub points: usize,
}

/// The kind of a numeric sensor for grouping: its device class, else `unit:<unit>`; `None`
/// for a state that is not a number or a sensor with neither.
pub fn sensor_key(state: &EntityState) -> Option<Box<str>> {
    numeric(state)?;
    if let Some(AttrValue::Str(c)) = attr(&state.attributes, "device_class") {
        return Some(c.clone());
    }
    match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) if !u.trim().is_empty() => {
            Some(format!("unit:{}", u.trim()).into())
        }
        _ => None,
    }
}

/// The built-in value a sensor feeds, if any (those keep their own menu entries).
fn builtin_of(state: &EntityState) -> Option<HeatValue> {
    match kind_of(state) {
        ValueKind::Temperature => Some(HeatValue::Temperature),
        ValueKind::Humidity => Some(HeatValue::Humidity),
        ValueKind::Co2 => Some(HeatValue::Co2),
        ValueKind::Generic => None,
    }
}

/// Whether `state` feeds `source` (power is computed per room, never matched here).
fn feeds(state: &EntityState, source: &HeatSource) -> bool {
    match source {
        HeatSource::Builtin(v) => builtin_of(state) == Some(*v),
        HeatSource::Power => false,
        HeatSource::Sensor(key) => {
            builtin_of(state).is_none() && sensor_key(state).as_deref() == Some(&**key)
        }
    }
}

/// The numeric sensors bound to each room: the room form's values and the sensor objects
/// standing inside it, as (floor, room, sensor).
fn room_sensors(house: &House) -> Vec<(usize, usize, EntityRef)> {
    let mut out: Vec<(usize, usize, EntityRef)> = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for (ri, r) in f.rooms.iter().enumerate() {
            for e in r.climate.iter().flat_map(|c| &c.values) {
                out.push((fi, ri, e.to_ref()));
            }
        }
        let mut objects: Vec<_> = f
            .objects
            .iter()
            .filter(|o| {
                matches!(
                    o.kind,
                    ObjectKind::Sensor(SensorKind::Climate | SensorKind::Generic)
                )
            })
            .filter_map(|o| o.entity.as_ref().map(|e| (o, e.to_ref())))
            .filter(|(_, e)| e.domain() == "sensor")
            .collect();
        objects.sort_by(|a, b| a.0.id.as_str().cmp(b.0.id.as_str()));
        for (o, e) in objects {
            let p = Vec2::new(o.pos.0, o.pos.1);
            if let Some(ri) = super::room::room_index_at(house, fi, p)
                && !out
                    .iter()
                    .any(|(f2, r2, e2)| (*f2, *r2) == (fi, ri) && *e2 == e)
            {
                out.push((fi, ri, e));
            }
        }
    }
    out
}

/// Every placed point sensor: (floor, floor point, sensor).
fn point_sensors(house: &House) -> Vec<(usize, Vec2, EntityRef)> {
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for m in &f.measurements {
            if let Some(e) = &m.entity {
                out.push((fi, Vec2::new(m.pos.0, m.pos.1), e.to_ref()));
            }
        }
    }
    out
}

/// The extra sources this house can show now (power and the sensor kinds), in a stable
/// order: power first, then the sensor keys sorted. The built-in values are not listed.
pub fn discover(house: &House, replica: &Replica) -> Vec<SourceEntry> {
    let mut out: Vec<SourceEntry> = Vec::new();
    let powered = super::energy::room_powers(house, replica).len();
    if powered > 0 {
        out.push(SourceEntry {
            source: HeatSource::Power,
            rooms: powered,
            points: 0,
        });
    }
    let mut sensors: Vec<SourceEntry> = Vec::new();
    let mut count = |e: &EntityRef, room: bool| {
        let Some(s) = replica.view(e) else { return };
        if builtin_of(s).is_some() {
            return;
        }
        let Some(key) = sensor_key(s) else { return };
        let i = match sensors
            .iter()
            .position(|x| matches!(&x.source, HeatSource::Sensor(k) if **k == *key))
        {
            Some(i) => i,
            None => {
                sensors.push(SourceEntry {
                    source: HeatSource::Sensor(key.into()),
                    rooms: 0,
                    points: 0,
                });
                sensors.len() - 1
            }
        };
        if room {
            sensors[i].rooms += 1;
        } else {
            sensors[i].points += 1;
        }
    };
    for (_, _, e) in room_sensors(house) {
        count(&e, true);
    }
    for (_, _, e) in point_sensors(house) {
        count(&e, false);
    }
    sensors.sort_by(|a, b| format!("{:?}", a.source).cmp(&format!("{:?}", b.source)));
    out.extend(sensors);
    out
}

/// The rooms and points that feed `source` now.
pub fn plan(house: &House, replica: &Replica, source: HeatSource) -> HeatPlan {
    let mut rooms: Vec<(usize, usize, RoomFeed)> = Vec::new();
    match &source {
        HeatSource::Power => {
            for (fi, ri, _) in super::energy::room_powers(house, replica) {
                rooms.push((fi, ri, RoomFeed::Power));
            }
        }
        HeatSource::Builtin(v) => {
            for c in crate::climate::effective_climate(house, replica) {
                if let Some(e) = c.for_heat(*v) {
                    rooms.push((c.floor, c.room, RoomFeed::Entity(e.clone())));
                }
            }
        }
        HeatSource::Sensor(_) => {
            for (fi, ri, e) in room_sensors(house) {
                let one_per_room = !rooms.iter().any(|(f, r, _)| (*f, *r) == (fi, ri));
                if one_per_room && replica.view(&e).is_some_and(|s| feeds(s, &source)) {
                    rooms.push((fi, ri, RoomFeed::Entity(e)));
                }
            }
        }
    }
    let points: Vec<_> = point_sensors(house)
        .into_iter()
        .filter(|(_, _, e)| replica.view(e).is_some_and(|s| feeds(s, &source)))
        .collect();
    let unit: Box<str> = match &source {
        HeatSource::Power => "W".into(),
        HeatSource::Builtin(HeatValue::Temperature) => "°C".into(),
        HeatSource::Builtin(HeatValue::Humidity) => "%".into(),
        HeatSource::Builtin(HeatValue::Co2) => "ppm".into(),
        HeatSource::Sensor(_) => rooms
            .iter()
            .filter_map(|(_, _, f)| match f {
                RoomFeed::Entity(e) => Some(e),
                RoomFeed::Power => None,
            })
            .chain(points.iter().map(|(_, _, e)| e))
            .find_map(
                |e| match attr(&replica.view(e)?.attributes, "unit_of_measurement") {
                    Some(AttrValue::Str(u)) => Some(u.trim().into()),
                    _ => None,
                },
            )
            .unwrap_or_default(),
    };
    HeatPlan {
        source,
        rooms,
        points,
        unit,
    }
}

/// The fixed scale of a sensor kind, when it has one.
fn fixed_scale(source: &HeatSource) -> Option<(f32, f32)> {
    match source {
        HeatSource::Builtin(v) => Some(v.scale()),
        HeatSource::Power => None,
        HeatSource::Sensor(key) => match &**key {
            "signal_strength" | "unit:dBm" => Some((-90.0, -30.0)),
            "illuminance" | "unit:lx" => Some((0.0, 500.0)),
            "pm25" => Some((0.0, 50.0)),
            "pm10" => Some((0.0, 100.0)),
            "sound_pressure" | "unit:dB" | "unit:dBA" => Some((30.0, 80.0)),
            "battery" | "moisture" | "unit:%" => Some((0.0, 100.0)),
            _ => None,
        },
    }
}

impl HeatPlan {
    /// Every sensor the plan reads (redraw bindings); power binds the house's power sensors
    /// and the entities of objects without one (smart plugs report as an attribute).
    pub fn entities(&self, house: &House) -> Vec<EntityRef> {
        let mut out: Vec<EntityRef> = Vec::new();
        let mut push = |e: &EntityRef| {
            if !out.contains(e) {
                out.push(e.clone());
            }
        };
        for (_, _, f) in &self.rooms {
            if let RoomFeed::Entity(e) = f {
                push(e);
            }
        }
        for (_, _, e) in &self.points {
            push(e);
        }
        if self.source == HeatSource::Power {
            for e in super::energy::power_entities(house) {
                push(&e);
            }
            for o in house.floors.iter().flat_map(|f| &f.objects) {
                if o.power.is_none()
                    && let Some(e) = &o.entity
                {
                    push(&e.to_ref());
                }
            }
        }
        out
    }

    /// Each room's value now: (floor, room, value), rooms without a value left out.
    pub fn room_values(&self, house: &House, replica: &Replica) -> Vec<(usize, usize, f32)> {
        self.rooms
            .iter()
            .filter_map(|(fi, ri, feed)| {
                let v = match feed {
                    RoomFeed::Power => super::energy::room_power(house, *fi, *ri, replica),
                    RoomFeed::Entity(e) => replica.view(e).and_then(numeric).map(|v| v as f32),
                }?;
                v.is_finite().then_some((*fi, *ri, v))
            })
            .collect()
    }

    /// Each point's value now: (floor, point, value).
    pub fn point_values(&self, replica: &Replica) -> Vec<(usize, Vec2, f32)> {
        self.points
            .iter()
            .filter_map(|(fi, p, e)| {
                let v = replica.view(e).and_then(numeric)? as f32;
                v.is_finite().then_some((*fi, *p, v))
            })
            .collect()
    }

    /// The scale (min, max): the kind's fixed one, else 0…the largest room for power, else
    /// the data's own range (widened when every value is the same).
    pub fn scale(
        &self,
        rooms: &[(usize, usize, f32)],
        points: &[(usize, Vec2, f32)],
    ) -> (f32, f32) {
        if let Some(s) = fixed_scale(&self.source) {
            return s;
        }
        let all = rooms.iter().map(|r| r.2).chain(points.iter().map(|p| p.2));
        let (lo, hi) = all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        if lo > hi {
            return (0.0, 1.0);
        }
        if self.source == HeatSource::Power {
            return (0.0, hi.max(100.0));
        }
        if hi - lo < 1e-3 {
            return (lo - 1.0, hi + 1.0);
        }
        (lo, hi)
    }

    /// Writes the plan's current values into `field` (cleared first) and answers the rooms'
    /// values normalised to the scale, for the mini scale. Points cover the rooms of their
    /// floor that have no room value; a room's own sensor wins.
    pub fn fill(
        &self,
        house: &House,
        replica: &Replica,
        field: &mut HeatField,
    ) -> Vec<(usize, usize, f32)> {
        field.clear();
        let rooms = self.room_values(house, replica);
        let points = self.point_values(replica);
        let scale = self.scale(&rooms, &points);
        for (fi, f) in house.floors.iter().enumerate() {
            let pts: Vec<(Vec2, f32)> = points
                .iter()
                .filter(|p| p.0 == fi)
                .map(|p| (p.1, p.2))
                .collect();
            if pts.is_empty() {
                continue;
            }
            let outlines: Vec<Vec<Vec2>> = f
                .rooms
                .iter()
                .enumerate()
                .filter(|(ri, _)| !rooms.iter().any(|r| (r.0, r.1) == (fi, *ri)))
                .map(|(_, r)| {
                    r.boundary
                        .iter()
                        .filter_map(|n| f.nodes.get(n).map(|&q| Vec2::from(q)))
                        .collect()
                })
                .collect();
            let refs: Vec<&[Vec2]> = outlines.iter().map(Vec::as_slice).collect();
            field.set_points(fi, &refs, &pts, scale);
        }
        let (lo, hi) = scale;
        let span = if (hi - lo).abs() < f32::EPSILON {
            1.0
        } else {
            hi - lo
        };
        let mut out = Vec::with_capacity(rooms.len());
        for (fi, ri, v) in rooms {
            let f = &house.floors[fi];
            field.set_room(fi, &f.rooms[ri], &f.nodes, Some(v), scale);
            out.push((fi, ri, ((v - lo) / span).clamp(0.0, 1.0)));
        }
        out
    }
}

/// The heatmap of an extra source: like [`crate::heat::HeatState`], for a [`HeatPlan`].
#[derive(Default)]
pub struct SourceHeat {
    plan: Option<HeatPlan>,
    field: Option<HeatField>,
    bound: Vec<EntityRef>,
    values: Vec<(usize, usize, f32)>,
    scale: (f32, f32),
    upload: bool,
}

impl SourceHeat {
    /// What it shows now.
    pub fn source(&self) -> Option<&HeatSource> {
        self.plan.as_ref().map(|p| &p.source)
    }

    /// Shows `source` for `house` (or nothing) and binds its sensors (visible while on).
    pub fn configure(
        &mut self,
        house: &House,
        source: Option<HeatSource>,
        replica: &Replica,
        policy: &mut RedrawPolicy,
    ) {
        policy.clear_bound(Vis::HEAT_SOURCE);
        self.upload = true;
        self.values.clear();
        let Some(source) = source else {
            self.plan = None;
            self.field = None;
            self.bound.clear();
            return;
        };
        let plan = plan(house, replica, source);
        self.bound = plan.entities(house);
        for id in &self.bound {
            policy.bind(id, Vis::HEAT_SOURCE, Class::Numeric);
            policy.set_visible(id, Vis::HEAT_SOURCE, true);
        }
        let mut field = self
            .field
            .take()
            .unwrap_or_else(|| HeatField::for_house(house));
        if field.layer_count()
            != house
                .floors
                .len()
                .clamp(1, floorlight_render::heat::HEAT_MAX_LAYERS)
        {
            field = HeatField::for_house(house);
        }
        self.values = plan.fill(house, replica, &mut field);
        self.scale = plan.scale(
            &plan.room_values(house, replica),
            &plan.point_values(replica),
        );
        self.field = Some(field);
        self.plan = Some(plan);
    }

    /// Refills the field when one of its sensors is among `dirty` (never per frame).
    pub fn apply_changes(&mut self, house: &House, replica: &Replica, dirty: &[EntityKey]) {
        let (Some(plan), Some(field)) = (self.plan.as_ref(), self.field.as_mut()) else {
            return;
        };
        let hit = self
            .bound
            .iter()
            .any(|id| replica.key_of(id).is_some_and(|k| dirty.contains(&k)));
        if hit {
            self.values = plan.fill(house, replica, field);
            self.scale = plan.scale(
                &plan.room_values(house, replica),
                &plan.point_values(replica),
            );
            self.upload = true;
        }
    }

    /// `(floor, room, value 0..=1)` of every room with a value (the mini scale's dots).
    pub fn values(&self) -> &[(usize, usize, f32)] {
        &self.values
    }

    /// Rooms and points that feed it (0: the legend explains why it is empty).
    pub fn sources(&self) -> usize {
        self.plan
            .as_ref()
            .map_or(0, |p| p.rooms.len() + p.points.len())
    }

    /// The legend's min, mid and max, e.g. `-90 dBm`, `-60 dBm`, `-30 dBm`.
    pub fn legend_labels(&self, lang: &str) -> [String; 3] {
        let unit = self.plan.as_ref().map_or("", |p| &*p.unit);
        let (lo, hi) = self.scale;
        let fmt = |v: f32| {
            let s = crate::overlay::format::number(f64::from(v), 0, true, lang);
            if unit.is_empty() {
                s
            } else {
                format!("{s} {unit}")
            }
        };
        [fmt(lo), fmt((lo + hi) / 2.0), fmt(hi)]
    }

    /// Whether the renderer needs [`SourceHeat::field_mut`] uploaded; clears the flag.
    pub fn take_upload(&mut self) -> bool {
        std::mem::take(&mut self.upload)
    }

    /// The field, `None` while off.
    pub fn field_mut(&mut self) -> Option<&mut HeatField> {
        self.field.as_mut()
    }
}

/// The message id of a source's menu label; sensor kinds without one show their key.
pub fn label_key(source: &HeatSource) -> Option<&'static str> {
    Some(match source {
        HeatSource::Builtin(HeatValue::Temperature) => "heat-temperature",
        HeatSource::Builtin(HeatValue::Humidity) => "heat-humidity",
        HeatSource::Builtin(HeatValue::Co2) => "heat-co2",
        HeatSource::Power => "heat-power",
        HeatSource::Sensor(k) => match &**k {
            "signal_strength" | "unit:dBm" => "heat-signal",
            "illuminance" | "unit:lx" => "heat-illuminance",
            "pm25" => "heat-pm25",
            "pm10" => "heat-pm10",
            "sound_pressure" | "unit:dB" | "unit:dBA" => "heat-noise",
            "battery" => "heat-battery",
            "moisture" => "heat-moisture",
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_house::{Entity, Measurement, from_ron_str};
    use floorlight_protocol::ServerMsg;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(floorlight_protocol::SourceId(0), id)
    }

    fn st(state: &str, attrs: &[(&str, &str)]) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs
                .iter()
                .map(|(k, v)| ((*k).into(), AttrValue::Str((*v).into())))
                .collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn replica(entities: Vec<(&str, EntityState)>) -> Replica {
        let mut rep = Replica::new();
        rep.apply(
            &ServerMsg::Snapshot {
                entities: entities.into_iter().map(|(id, s)| (r(id), s)).collect(),
            },
            0,
        );
        rep
    }

    fn rssi(v: &str) -> EntityState {
        st(
            v,
            &[
                ("device_class", "signal_strength"),
                ("unit_of_measurement", "dBm"),
            ],
        )
    }

    /// The minimal house with two Wi-Fi points in its room and a lux sensor in the room.
    fn house() -> House {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        let f = &mut h.floors[0];
        let c = floorlight_house::rooms::label_point(f, &f.rooms[0]).unwrap();
        for (id, e, dx) in [("m1", "sensor.ap_a", -0.5), ("m2", "sensor.ap_b", 0.5)] {
            f.measurements.push(Measurement {
                id: id.into(),
                pos: (c.x + dx, c.y, 1.0),
                entity: Some(Entity(e.into())),
            });
        }
        let mut lux = f.objects[0].clone();
        lux.id = "lux".into();
        lux.kind = ObjectKind::Sensor(SensorKind::Generic);
        lux.entity = Some(Entity("sensor.lux".into()));
        lux.pos = (c.x, c.y, 1.0);
        f.objects.push(lux);
        h
    }

    #[test]
    fn keys_group_by_class_then_unit() {
        assert_eq!(sensor_key(&rssi("-60")).as_deref(), Some("signal_strength"));
        assert_eq!(
            sensor_key(&st("3", &[("unit_of_measurement", "µg/m³")])).as_deref(),
            Some("unit:µg/m³")
        );
        assert_eq!(
            sensor_key(&st("on", &[("device_class", "power")])),
            None,
            "not a number"
        );
        assert_eq!(sensor_key(&st("3", &[])), None, "nothing to group by");
    }

    #[test]
    fn discovery_lists_power_and_sensor_kinds_but_not_the_builtins() {
        let h = house();
        let rep = replica(vec![
            ("sensor.ap_a", rssi("-50")),
            ("sensor.ap_b", rssi("-70")),
            ("sensor.lux", st("120", &[("device_class", "illuminance")])),
        ]);
        let found = discover(&h, &rep);
        assert_eq!(
            found,
            [
                SourceEntry {
                    source: HeatSource::Sensor("illuminance".into()),
                    rooms: 1,
                    points: 0
                },
                SourceEntry {
                    source: HeatSource::Sensor("signal_strength".into()),
                    rooms: 0,
                    points: 2
                },
            ]
        );
        // a temperature point feeds the built-in temperature, not a new entry
        let rep = replica(vec![(
            "sensor.ap_a",
            st("21", &[("device_class", "temperature")]),
        )]);
        assert!(discover(&h, &rep).is_empty());
        let p = plan(&h, &rep, HeatSource::Builtin(HeatValue::Temperature));
        assert_eq!(p.points.len(), 1);
    }

    #[test]
    fn point_sensors_fill_their_room_on_the_fixed_scale() {
        let h = house();
        let rep = replica(vec![
            ("sensor.ap_a", rssi("-50")),
            ("sensor.ap_b", rssi("-70")),
        ]);
        let p = plan(&h, &rep, HeatSource::Sensor("signal_strength".into()));
        assert_eq!((p.rooms.len(), p.points.len(), &*p.unit), (0, 2, "dBm"));
        let mut field = HeatField::for_house(&h);
        let rooms = p.fill(&h, &rep, &mut field);
        assert!(rooms.is_empty());
        let covered: Vec<u8> = field
            .layer(0)
            .iter()
            .filter(|t| t[1] == 255)
            .map(|t| t[0])
            .collect();
        assert!(!covered.is_empty());
        // −70…−50 dBm on −90…−30: between 1/3 and 2/3 of the ramp
        assert!(
            covered.iter().all(|v| (85..=170).contains(v)),
            "{covered:?}"
        );
        assert_eq!(p.scale(&[], &[]), (-90.0, -30.0));
    }

    #[test]
    fn a_room_sensor_wins_over_points_and_unknown_kinds_scale_by_data() {
        let mut h = house();
        h.floors[0].measurements.clear();
        let rep = replica(vec![(
            "sensor.lux",
            st("7", &[("unit_of_measurement", "ppb")]),
        )]);
        let p = plan(&h, &rep, HeatSource::Sensor("unit:ppb".into()));
        assert_eq!(p.rooms, [(0, 0, RoomFeed::Entity(r("sensor.lux")))]);
        let vals = p.room_values(&h, &rep);
        assert_eq!(p.scale(&vals, &[]), (6.0, 8.0), "one value: widened");
        let mut field = HeatField::for_house(&h);
        assert_eq!(p.fill(&h, &rep, &mut field), [(0, 0, 0.5)]);
    }

    #[test]
    fn the_state_refills_only_when_a_bound_sensor_changed() {
        let h = house();
        let mut rep = replica(vec![
            ("sensor.ap_a", rssi("-50")),
            ("sensor.ap_b", rssi("-70")),
        ]);
        let mut policy = RedrawPolicy::default();
        let mut s = SourceHeat::default();
        s.configure(
            &h,
            Some(HeatSource::Sensor("signal_strength".into())),
            &rep,
            &mut policy,
        );
        assert!(s.take_upload());
        assert_eq!(s.sources(), 2);
        assert_eq!(s.legend_labels("en")[0], "-90 dBm");
        s.apply_changes(&h, &rep, &[]);
        assert!(!s.take_upload(), "nothing changed");
        rep = replica(vec![
            ("sensor.ap_a", rssi("-30")),
            ("sensor.ap_b", rssi("-70")),
        ]);
        let key = rep.key_of(&r("sensor.ap_a")).unwrap();
        s.apply_changes(&h, &rep, &[key]);
        assert!(s.take_upload());
        s.configure(&h, None, &rep, &mut policy);
        assert!(s.field_mut().is_none() && s.source().is_none());
    }

    #[test]
    fn labels_exist_for_the_known_kinds() {
        assert_eq!(label_key(&HeatSource::Power), Some("heat-power"));
        assert_eq!(
            label_key(&HeatSource::Sensor("unit:dBm".into())),
            Some("heat-signal")
        );
        assert_eq!(label_key(&HeatSource::Sensor("unit:ppb".into())), None);
    }
}
