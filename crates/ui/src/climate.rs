//! A room's effective climate (phase 6 plan, Task 5.F.3, decision D1): its explicit
//! `RoomClimate` first, then the bound sensor objects standing inside its outline,
//! classified by `device_class` (or unit). Several candidates: the lowest object id wins.

use floorlight_core::Replica;
use floorlight_house::{House, ObjectKind, SensorKind};
use floorlight_protocol::EntityRef;
use floorlight_render::heat::HeatValue;
use glam::Vec2;

use crate::overlay::format::{ValueKind, kind_of};

/// The sensors of one room, explicit or found.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RoomClimateView {
    pub floor: usize,
    pub room: usize,
    pub temperature: Option<EntityRef>,
    pub humidity: Option<EntityRef>,
    pub co2: Option<EntityRef>,
    /// Further explicit values (the room form's list).
    pub values: Vec<EntityRef>,
}

impl RoomClimateView {
    pub fn is_empty(&self) -> bool {
        self.temperature.is_none()
            && self.humidity.is_none()
            && self.co2.is_none()
            && self.values.is_empty()
    }

    /// The sensor for a heatmap value.
    pub fn for_heat(&self, v: HeatValue) -> Option<&EntityRef> {
        match v {
            HeatValue::Temperature => self.temperature.as_ref(),
            HeatValue::Humidity => self.humidity.as_ref(),
            HeatValue::Co2 => self.co2.as_ref(),
        }
    }
}

/// Every room with at least one sensor, sorted by (floor, room).
pub fn effective_climate(house: &House, replica: &Replica) -> Vec<RoomClimateView> {
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        let mut views: Vec<RoomClimateView> = f
            .rooms
            .iter()
            .enumerate()
            .map(|(ri, r)| {
                let c = r.climate.as_ref();
                let get = |e: Option<&floorlight_house::Entity>| e.map(|e| e.to_ref());
                RoomClimateView {
                    floor: fi,
                    room: ri,
                    temperature: get(c.and_then(|c| c.temperature.as_ref())),
                    humidity: get(c.and_then(|c| c.humidity.as_ref())),
                    co2: get(c.and_then(|c| c.co2.as_ref())),
                    values: c
                        .map(|c| c.values.iter().map(|e| e.to_ref()).collect())
                        .unwrap_or_default(),
                }
            })
            .collect();
        let mut sensors: Vec<_> = f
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
        sensors.sort_by(|a, b| a.0.id.as_str().cmp(b.0.id.as_str()));
        for (o, e) in sensors {
            let Some(room) = floorlight_house::rooms::room_at(f, Vec2::new(o.pos.0, o.pos.1))
            else {
                continue;
            };
            let Some(ri) = f.rooms.iter().position(|r| r.id == room.id) else {
                continue;
            };
            let Some(kind) = replica.view(&e).map(kind_of) else {
                continue;
            };
            let v = &mut views[ri];
            let slot = match kind {
                ValueKind::Temperature => &mut v.temperature,
                ValueKind::Humidity => &mut v.humidity,
                ValueKind::Co2 => &mut v.co2,
                ValueKind::Generic => continue,
            };
            if slot.is_none() {
                *slot = Some(e);
            }
        }
        out.extend(views.into_iter().filter(|v| !v.is_empty()));
    }
    out
}

/// How many rooms have a sensor for `value`.
pub fn heat_source_count(views: &[RoomClimateView], value: HeatValue) -> usize {
    views.iter().filter(|v| v.for_heat(value).is_some()).count()
}
