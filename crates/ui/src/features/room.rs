//! Room control (1.3, ADR 0067): a tap on a room's floor or label opens its devices at
//! once, grouped, with "All off" / "All on", one brightness for every dimmable light and
//! the room's scenes.
//!
//! [`RoomVm::build`] reads the house and the replica (never per frame: the shell rebuilds
//! it when the sheet opens and when a bound entity changed). Commands come from
//! [`floorlight_core::batch_commands`], one optimistic call per entity.

use floorlight_core::batch::{brightness_pct, is_dimmable};
use floorlight_core::{BatchAction, Replica, batch_commands};
use floorlight_house::{House, ObjectId, RoomId};
use floorlight_protocol::{Command, EntityRef};
use glam::Vec2;

/// A group of the room sheet, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupKind {
    Lights,
    Covers,
    Climate,
    Media,
    Switches,
    Sensors,
}

impl GroupKind {
    /// The group an entity of `domain` belongs to; `None` for domains the sheet leaves out
    /// (cameras, vacuums and triggers have their own places).
    pub fn of_domain(domain: &str) -> Option<Self> {
        Some(match domain {
            "light" => Self::Lights,
            "cover" => Self::Covers,
            "climate" | "fan" => Self::Climate,
            "media_player" => Self::Media,
            "switch" | "input_boolean" | "lock" => Self::Switches,
            "sensor" | "binary_sensor" => Self::Sensors,
            _ => return None,
        })
    }

    /// The Fluent key of the group's heading.
    pub fn key(self) -> &'static str {
        match self {
            Self::Lights => "room-group-lights",
            Self::Covers => "room-group-covers",
            Self::Climate => "room-group-climate",
            Self::Media => "room-group-media",
            Self::Switches => "room-group-switches",
            Self::Sensors => "room-group-sensors",
        }
    }
}

/// One device row.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomEntry {
    /// The object it is bound to (`None` for room-level sensors and scenes).
    pub object: Option<ObjectId>,
    pub entity: EntityRef,
    /// The friendly name, else the entity id.
    pub name: String,
    pub state: String,
    /// On, open or playing.
    pub active: bool,
}

/// One group of rows.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomGroup {
    pub kind: GroupKind,
    pub entries: Vec<RoomEntry>,
}

/// Everything the room sheet shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomVm {
    pub floor: usize,
    pub room: RoomId,
    pub name: String,
    pub outdoor: bool,
    /// Non-empty groups in [`GroupKind`] order.
    pub groups: Vec<RoomGroup>,
    /// The room's scenes, scripts and buttons, in the house file's order.
    pub scenes: Vec<RoomEntry>,
    /// Entities "All on" / "All off" switches.
    pub switchable: Vec<EntityRef>,
    /// Dimmable lights for the brightness slider.
    pub dimmable: Vec<EntityRef>,
    pub covers: Vec<EntityRef>,
    /// Something switchable is on.
    pub any_on: bool,
    /// The mean brightness of the dimmable lights that are on (0–100).
    pub brightness_pct: Option<f32>,
    /// The room's power now, watts (its meter or the sum of its objects; 1.3 energy).
    pub power_w: Option<f32>,
    /// "Clean this room": the house's vacuum and the room's segment id (1.3).
    pub vacuum: Option<(EntityRef, Box<str>)>,
}

fn name_of(replica: &Replica, id: &EntityRef) -> String {
    replica
        .view(id)
        .map(|s| crate::panel::display_name(id, s).to_owned())
        .unwrap_or_else(|| id.id.as_str().to_owned())
}

fn entry(replica: &Replica, object: Option<ObjectId>, id: EntityRef) -> RoomEntry {
    let state = replica
        .view(&id)
        .map(|s| s.state.to_string())
        .unwrap_or_default();
    let active = matches!(
        state.as_str(),
        "on" | "open" | "opening" | "playing" | "heat" | "cool"
    );
    RoomEntry {
        object,
        name: name_of(replica, &id),
        entity: id,
        state,
        active,
    }
}

/// The index of the room under floor point `p` on floor `floor` (the smallest room that
/// contains it).
pub fn room_index_at(house: &House, floor: usize, p: Vec2) -> Option<usize> {
    let f = house.floors.get(floor)?;
    let room = floorlight_house::rooms::room_at(f, p)?;
    f.rooms.iter().position(|r| r.id == room.id)
}

impl RoomVm {
    /// The view of room `room` on floor `floor`, or `None` if it does not exist.
    pub fn build(house: &House, floor: usize, room: &RoomId, replica: &Replica) -> Option<Self> {
        let f = house.floors.get(floor)?;
        let ri = f.rooms.iter().position(|r| r.id == *room)?;
        let r = &f.rooms[ri];
        let mut rows: Vec<(GroupKind, RoomEntry)> = Vec::new();
        let mut seen: Vec<EntityRef> = Vec::new();
        // objects the room's "All on" / "All off" and brightness leave alone (owner E3)
        let mut kept: Vec<EntityRef> = Vec::new();
        for o in &f.objects {
            let Some(e) = o.entity.as_ref().map(|e| e.to_ref()) else {
                continue;
            };
            if room_index_at(house, floor, Vec2::new(o.pos.0, o.pos.1)) != Some(ri) {
                continue;
            }
            let Some(kind) = GroupKind::of_domain(e.domain()) else {
                continue;
            };
            if seen.contains(&e) {
                continue;
            }
            seen.push(e.clone());
            if !o.room_switch {
                kept.push(e.clone());
            }
            rows.push((kind, entry(replica, Some(o.id.clone()), e)));
        }
        // the room's own sensors (climate, occupancy) after the objects
        let room_sensors = r
            .climate
            .iter()
            .flat_map(|c| c.entities())
            .chain(&r.occupancy)
            .chain(&r.power)
            .map(|e| e.to_ref());
        for e in room_sensors {
            if !seen.contains(&e) {
                seen.push(e.clone());
                rows.push((GroupKind::Sensors, entry(replica, None, e)));
            }
        }
        rows.sort_by_key(|(k, _)| *k);
        let mut groups: Vec<RoomGroup> = Vec::new();
        for (kind, e) in rows {
            match groups.last_mut() {
                Some(g) if g.kind == kind => g.entries.push(e),
                _ => groups.push(RoomGroup {
                    kind,
                    entries: vec![e],
                }),
            }
        }
        let all: Vec<&RoomEntry> = groups.iter().flat_map(|g| &g.entries).collect();
        let batched = |e: &&&RoomEntry| !kept.contains(&e.entity);
        let switchable: Vec<EntityRef> = all
            .iter()
            .filter(batched)
            .filter(|e| floorlight_core::batch::POWER_DOMAINS.contains(&e.entity.domain()))
            .map(|e| e.entity.clone())
            .collect();
        let dimmable: Vec<EntityRef> = all
            .iter()
            .filter(batched)
            .filter(|e| {
                e.entity.domain() == "light" && replica.view(&e.entity).is_some_and(is_dimmable)
            })
            .map(|e| e.entity.clone())
            .collect();
        let covers = all
            .iter()
            .filter(|e| e.entity.domain() == "cover")
            .map(|e| e.entity.clone())
            .collect();
        let any_on = switchable
            .iter()
            .any(|id| replica.view(id).is_some_and(|s| &*s.state == "on"));
        let levels: Vec<f32> = dimmable
            .iter()
            .filter_map(|id| replica.view(id).and_then(brightness_pct))
            .collect();
        let brightness_pct =
            (!levels.is_empty()).then(|| levels.iter().sum::<f32>() / levels.len() as f32);
        let scenes = r
            .scenes
            .iter()
            .map(|e| entry(replica, None, e.to_ref()))
            .collect();
        Some(Self {
            floor,
            room: r.id.clone(),
            name: r.name.clone(),
            outdoor: r.outdoor,
            groups,
            scenes,
            switchable,
            dimmable,
            covers,
            any_on,
            brightness_pct,
            power_w: super::energy::room_power(house, floor, ri, replica),
            vacuum: r
                .vacuum_segment
                .clone()
                .and_then(|seg| Some((super::vacuum::house_vacuum(house)?, seg))),
        })
    }

    /// Every entity the sheet shows (to bind them for redraws).
    pub fn entities(&self) -> impl Iterator<Item = &EntityRef> {
        self.groups
            .iter()
            .flat_map(|g| g.entries.iter().map(|e| &e.entity))
            .chain(self.scenes.iter().map(|e| &e.entity))
    }

    /// "All on" (`true`) or "All off".
    pub fn power(&self, replica: &Replica, on: bool) -> Vec<Command> {
        batch_commands(replica, &self.switchable, BatchAction::Power(on))
    }

    /// One brightness for every dimmable light.
    pub fn brightness(&self, replica: &Replica, pct: f32) -> Vec<Command> {
        batch_commands(replica, &self.dimmable, BatchAction::BrightnessPct(pct))
    }

    /// Every cover open or closed.
    pub fn covers(&self, replica: &Replica, open: bool) -> Vec<Command> {
        batch_commands(replica, &self.covers, BatchAction::Covers(open))
    }

    /// "Clean this room", when the house has a vacuum and the room a segment id.
    pub fn clean(&self) -> Option<Command> {
        let (v, seg) = self.vacuum.as_ref()?;
        Some(super::vacuum::clean_room_command(v, seg))
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::{Entity, Object, ObjectKind, from_ron_str};
    use floorlight_protocol::{AttrValue, EntityState, ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, attrs: Vec<(&str, AttrValue)>) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    /// The minimal house (one room `r1`, 0..5 × 0..4) with objects bound to `entities`,
    /// all inside the room except `outside`.
    fn house(entities: &[&str], outside: &str) -> House {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        let f = &mut h.floors[0];
        let template = f.objects[0].clone();
        f.objects.clear();
        for (i, e) in entities.iter().enumerate() {
            let mut o: Object = template.clone();
            o.id = ObjectId(format!("o{i}").into());
            o.kind = ObjectKind::Box;
            o.entity = Some(Entity((*e).into()));
            o.pos = if *e == outside {
                (9.0, 9.0, 0.0)
            } else {
                (1.0 + i as f32 * 0.3, 1.0, 0.0)
            };
            f.objects.push(o);
        }
        f.rooms[0].scenes = vec![Entity("scene.movie".into())];
        h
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

    fn dimmable_on(b: f64) -> EntityState {
        st("on", vec![("brightness", AttrValue::Num(b))])
    }

    #[test]
    fn devices_are_grouped_in_order_and_outside_objects_are_left_out() {
        let h = house(
            &[
                "switch.fan",
                "light.a",
                "cover.blind",
                "light.far",
                "sensor.t",
            ],
            "light.far",
        );
        let rep = replica(vec![
            ("switch.fan", st("off", vec![])),
            ("light.a", dimmable_on(255.0)),
            ("cover.blind", st("open", vec![])),
            ("light.far", st("on", vec![])),
            ("sensor.t", st("21", vec![])),
        ]);
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        let kinds: Vec<GroupKind> = vm.groups.iter().map(|g| g.kind).collect();
        assert_eq!(
            kinds,
            [
                GroupKind::Lights,
                GroupKind::Covers,
                GroupKind::Switches,
                GroupKind::Sensors
            ]
        );
        assert_eq!(vm.groups[0].entries.len(), 1, "the far light is in no room");
        assert_eq!(vm.scenes[0].entity, r("scene.movie"));
        assert!(vm.any_on);
        assert_eq!(vm.brightness_pct, Some(100.0));
    }

    #[test]
    fn all_off_and_brightness_use_the_batch() {
        let h = house(&["light.a", "light.b", "switch.s"], "");
        let rep = replica(vec![
            ("light.a", dimmable_on(128.0)),
            ("light.b", st("off", vec![])),
            ("switch.s", st("on", vec![])),
        ]);
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        assert_eq!(vm.power(&rep, false).len(), 2, "light.a and switch.s");
        assert_eq!(vm.power(&rep, true).len(), 1, "light.b");
        assert_eq!(vm.dimmable, [r("light.a")]);
        assert_eq!(vm.brightness(&rep, 80.0).len(), 1);
    }

    /// Owner decision E3: an object marked `room_switch: false` (a fridge plug) stays on
    /// with "All off" and is left alone by "All on" and the brightness slider, but is still
    /// listed and switchable on its own.
    #[test]
    fn all_off_leaves_an_opted_out_object_alone() {
        let mut h = house(&["light.a", "switch.fridge", "light.night"], "");
        h.floors[0].objects[1].room_switch = false;
        h.floors[0].objects[2].room_switch = false;
        let rep = replica(vec![
            ("light.a", dimmable_on(128.0)),
            ("switch.fridge", st("on", vec![])),
            ("light.night", dimmable_on(20.0)),
        ]);
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        assert_eq!(vm.switchable, [r("light.a")]);
        assert_eq!(vm.dimmable, [r("light.a")]);
        let off = vm.power(&rep, false);
        assert_eq!(off.len(), 1, "only light.a: {off:?}");
        assert_eq!(off[0].target(), &r("light.a"));
        let listed = vm.groups.iter().map(|g| g.entries.len()).sum::<usize>();
        assert_eq!(listed, 3, "every object is still listed");
    }

    #[test]
    fn room_sensors_join_the_sensor_group() {
        let mut h = house(&["light.a"], "");
        h.floors[0].rooms[0].power = Some(Entity("sensor.room_power".into()));
        let rep = replica(vec![
            ("light.a", st("off", vec![])),
            ("sensor.room_power", st("120", vec![])),
        ]);
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        let sensors = vm
            .groups
            .iter()
            .find(|g| g.kind == GroupKind::Sensors)
            .unwrap();
        assert_eq!(sensors.entries[0].entity, r("sensor.room_power"));
        assert!(!vm.any_on);
        assert_eq!(vm.brightness_pct, None);
    }

    #[test]
    fn a_room_with_a_segment_offers_cleaning_when_the_house_has_a_vacuum() {
        let mut h = house(&["vacuum.robo"], "");
        h.floors[0].objects[0].kind = ObjectKind::Vacuum;
        let rep = replica(vec![("vacuum.robo", st("docked", vec![]))]);
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        assert!(vm.clean().is_none(), "no segment id");
        h.floors[0].rooms[0].vacuum_segment = Some("16".into());
        let vm = RoomVm::build(&h, 0, &RoomId::from("r1"), &rep).unwrap();
        let Some(Command::CallService { service, .. }) = vm.clean() else {
            panic!("a clean command")
        };
        assert_eq!(&*service, "send_command");
    }

    #[test]
    fn room_under_a_point() {
        let h = house(&[], "");
        assert_eq!(room_index_at(&h, 0, Vec2::new(2.0, 2.0)), Some(0));
        assert_eq!(room_index_at(&h, 0, Vec2::new(20.0, 2.0)), None);
        assert!(RoomVm::build(&h, 0, &RoomId::from("nope"), &replica(vec![])).is_none());
    }
}
