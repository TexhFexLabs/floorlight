//! Energy (1.3, ADR 0067): power badges on objects, room totals, the "power" heatmap
//! values and the home's flow (grid, solar, battery, home) for the energy card. Values are
//! read from `sensor`s in W or kW; nothing animates (idle = 0 frames, SPEC §5).

use floorlight_core::Replica;
use floorlight_house::{EnergyFlow, House, Object};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};
use glam::Vec2;

/// Watts of a power reading: a numeric state in W, kW or mW (by `unit_of_measurement`,
/// W when it has none and the device class is `power`).
pub fn watts(state: &EntityState) -> Option<f32> {
    let v: f32 = state
        .state
        .trim()
        .parse()
        .ok()
        .filter(|v: &f32| v.is_finite())?;
    let unit = match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) => u.trim().to_owned(),
        _ => String::new(),
    };
    let class_power = matches!(attr(&state.attributes, "device_class"), Some(AttrValue::Str(c)) if &**c == "power");
    match unit.as_str() {
        "W" => Some(v),
        "kW" => Some(v * 1000.0),
        "mW" => Some(v / 1000.0),
        "" if class_power => Some(v),
        _ => None,
    }
}

/// An object's power: its `power` sensor, else its own entity when that is a power
/// sensor, else a `current_power_w` / `power` attribute of its entity (smart plugs).
pub fn object_power(o: &Object, replica: &Replica) -> Option<f32> {
    if let Some(p) = &o.power {
        return replica.view(&p.to_ref()).and_then(watts);
    }
    let s = replica.view(&o.entity.as_ref()?.to_ref())?;
    watts(s).or_else(|| {
        ["current_power_w", "power"]
            .iter()
            .find_map(|k| match attr(&s.attributes, k) {
                Some(AttrValue::Num(w)) if w.is_finite() => Some(*w as f32),
                _ => None,
            })
    })
}

/// A room's power: its own meter when it has one, else the sum of its objects' power
/// (`None` when nothing in it reports power).
pub fn room_power(house: &House, floor: usize, room: usize, replica: &Replica) -> Option<f32> {
    let f = house.floors.get(floor)?;
    let r = f.rooms.get(room)?;
    if let Some(m) = &r.power {
        return replica.view(&m.to_ref()).and_then(watts);
    }
    let mut sum = None;
    for o in &f.objects {
        if super::room::room_index_at(house, floor, Vec2::new(o.pos.0, o.pos.1)) != Some(room) {
            continue;
        }
        if let Some(w) = object_power(o, replica) {
            *sum.get_or_insert(0.0) += w;
        }
    }
    sum
}

/// `(floor, room, watts)` of every room with a power value (the "power" heatmap).
pub fn room_powers(house: &House, replica: &Replica) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for ri in 0..f.rooms.len() {
            if let Some(w) = room_power(house, fi, ri, replica) {
                out.push((fi, ri, w));
            }
        }
    }
    out
}

/// Every power sensor the house shows (badges, rooms, the flow), for redraw bindings.
pub fn power_entities(house: &House) -> Vec<EntityRef> {
    let mut out: Vec<EntityRef> = Vec::new();
    let mut push = |e: EntityRef| {
        if !out.contains(&e) {
            out.push(e);
        }
    };
    for f in &house.floors {
        for o in &f.objects {
            if let Some(p) = &o.power {
                push(p.to_ref());
            }
        }
        for r in &f.rooms {
            if let Some(p) = &r.power {
                push(p.to_ref());
            }
        }
    }
    for e in house.energy.iter().flat_map(EnergyFlow::entities) {
        push(e.to_ref());
    }
    out
}

/// The home's power flow now, watts. `None`: that sensor is not bound or has no value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowSummary {
    /// Positive: importing from the grid; negative: exporting.
    pub grid: Option<f32>,
    pub solar: Option<f32>,
    /// Positive: the battery discharges into the home; negative: it charges.
    pub battery: Option<f32>,
    /// The home's consumption: its own sensor, else grid + solar + battery.
    pub home: Option<f32>,
}

impl FlowSummary {
    pub fn read(flow: &EnergyFlow, replica: &Replica) -> Self {
        let get = |e: &Option<floorlight_house::Entity>| {
            e.as_ref()
                .and_then(|e| replica.view(&e.to_ref()))
                .and_then(watts)
        };
        let (grid, solar, battery) = (get(&flow.grid), get(&flow.solar), get(&flow.battery));
        let home = get(&flow.home).or_else(|| {
            let parts = [grid, solar, battery];
            parts
                .iter()
                .any(Option::is_some)
                .then(|| parts.iter().flatten().sum::<f32>().max(0.0))
        });
        Self {
            grid,
            solar,
            battery,
            home,
        }
    }

    /// The share of the home's use that comes from solar and battery (0–1).
    pub fn self_supply(&self) -> Option<f32> {
        let home = self.home.filter(|h| *h > 1.0)?;
        let own = self.solar.unwrap_or(0.0).max(0.0) + self.battery.unwrap_or(0.0).max(0.0);
        Some((own / home).clamp(0.0, 1.0))
    }
}

/// A badge's text: "850 W", "1.2 kW" ("1,2 kW" in German); below 10 W one decimal.
pub fn power_text(w: f32, lang: &str) -> String {
    let a = w.abs();
    let s = if a >= 1000.0 {
        format!("{:.1} kW", w / 1000.0)
    } else if a >= 10.0 {
        format!("{} W", w.round() as i64)
    } else {
        format!("{w:.1} W")
    };
    if lang.starts_with("de") {
        s.replace('.', ",")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::{Entity, ObjectKind, from_ron_str};
    use floorlight_protocol::{ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, attrs: &[(&str, AttrValue)]) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs
                .iter()
                .map(|(k, v)| ((*k).into(), v.clone()))
                .collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn unit(u: &str) -> (&'static str, AttrValue) {
        ("unit_of_measurement", AttrValue::Str(u.into()))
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

    #[test]
    fn watts_from_units_and_classes() {
        assert_eq!(watts(&st("850", &[unit("W")])), Some(850.0));
        assert_eq!(watts(&st("1.25", &[unit("kW")])), Some(1250.0));
        assert_eq!(watts(&st("500", &[unit("mW")])), Some(0.5));
        let class = ("device_class", AttrValue::Str("power".into()));
        assert_eq!(watts(&st("12", &[class])), Some(12.0));
        assert_eq!(watts(&st("21.5", &[unit("°C")])), None);
        assert_eq!(watts(&st("unavailable", &[unit("W")])), None);
    }

    fn house() -> House {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        let f = &mut h.floors[0];
        let t = f.objects[0].clone();
        f.objects.clear();
        for (id, entity, power, x) in [
            ("tv", "media_player.tv", Some("sensor.tv_power"), 1.0),
            ("plug", "switch.plug", None, 2.0),
            ("far", "switch.far", Some("sensor.far_power"), 20.0),
        ] {
            let mut o = t.clone();
            o.id = id.into();
            o.kind = ObjectKind::Box;
            o.entity = Some(Entity(entity.into()));
            o.power = power.map(|p| Entity(p.into()));
            o.pos = (x, 1.0, 0.0);
            f.objects.push(o);
        }
        h
    }

    #[test]
    fn room_total_sums_its_objects_unless_it_has_a_meter() {
        let mut h = house();
        let rep = replica(vec![
            ("sensor.tv_power", st("80", &[unit("W")])),
            (
                "switch.plug",
                st("on", &[("current_power_w", AttrValue::Num(20.5))]),
            ),
            ("sensor.far_power", st("1000", &[unit("W")])),
            ("sensor.room_meter", st("0.2", &[unit("kW")])),
        ]);
        assert_eq!(
            room_power(&h, 0, 0, &rep),
            Some(100.5),
            "the far object is outside"
        );
        h.floors[0].rooms[0].power = Some(Entity("sensor.room_meter".into()));
        assert_eq!(room_power(&h, 0, 0, &rep), Some(200.0));
        assert_eq!(room_powers(&h, &rep), [(0, 0, 200.0)]);
        let ids: Vec<String> = power_entities(&h)
            .iter()
            .map(|e| e.id.as_str().to_owned())
            .collect();
        assert_eq!(
            ids,
            ["sensor.tv_power", "sensor.far_power", "sensor.room_meter"]
        );
    }

    #[test]
    fn a_room_without_power_has_no_total() {
        let h = house();
        assert_eq!(room_power(&h, 0, 0, &replica(vec![])), None);
    }

    #[test]
    fn flow_balances_when_home_is_not_bound() {
        let flow = EnergyFlow {
            grid: Some(Entity("sensor.grid".into())),
            solar: Some(Entity("sensor.pv".into())),
            battery: Some(Entity("sensor.bat".into())),
            home: None,
        };
        let rep = replica(vec![
            ("sensor.grid", st("-300", &[unit("W")])),
            ("sensor.pv", st("2.1", &[unit("kW")])),
            ("sensor.bat", st("-800", &[unit("W")])),
        ]);
        let f = FlowSummary::read(&flow, &rep);
        assert_eq!(
            f.home,
            Some(1000.0),
            "2100 solar − 300 export − 800 charging"
        );
        assert_eq!(f.self_supply(), Some(1.0));
        let empty = FlowSummary::read(&EnergyFlow::default(), &rep);
        assert_eq!(empty.home, None);
        assert_eq!(empty.self_supply(), None);
    }

    #[test]
    fn badge_text() {
        assert_eq!(power_text(850.4, "en"), "850 W");
        assert_eq!(power_text(1234.0, "en"), "1.2 kW");
        assert_eq!(power_text(1234.0, "de"), "1,2 kW");
        assert_eq!(power_text(4.25, "en"), "4.2 W");
        assert_eq!(power_text(-300.0, "en"), "-300 W");
    }
}
