//! Hidden floors and rooms per device (P10.6.3, design §4.5 item 8): a display filter,
//! not access control. Hidden floors leave the floor stack and the 3D view; hidden rooms
//! lose their objects in the 3D view and leave lists, search, the quick pill and the
//! alerts. Ids the current house does not have are ignored (review focus 4).

use std::collections::{BTreeSet, HashSet};

use floorlight_house::{Floor, House};
use floorlight_protocol::EntityRef;

/// The filter resolved against one house.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hidden {
    /// Per floor index: hidden. Empty when no floor is hidden.
    floors: Vec<bool>,
    /// Room ids of the house that are hidden.
    rooms: BTreeSet<String>,
    /// Entities of hidden floors and rooms (objects, room climate and occupancy).
    entities: HashSet<EntityRef>,
}

/// Reads a stored id list (`"a,b"`); blanks are dropped.
pub fn parse_ids(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The inverse of [`parse_ids`].
pub fn ids_text(ids: &[String]) -> String {
    ids.join(",")
}

fn room_entities(r: &floorlight_house::Room) -> impl Iterator<Item = EntityRef> + '_ {
    let c = r.climate.as_ref();
    c.into_iter()
        .flat_map(|c| {
            [&c.temperature, &c.humidity, &c.co2]
                .into_iter()
                .flatten()
                .chain(&c.values)
        })
        .chain(&r.occupancy)
        .map(floorlight_house::Entity::to_ref)
}

impl Hidden {
    /// The filter for `house` from the device's floor and room ids. Hiding every floor
    /// would leave nothing to show: then floors are not hidden at all.
    pub fn resolve(house: &House, floors: &[String], rooms: &[String]) -> Self {
        let mut mask: Vec<bool> = house
            .floors
            .iter()
            .map(|f| floors.iter().any(|id| id == f.id.as_str()))
            .collect();
        if !mask.contains(&true) || !mask.contains(&false) {
            mask.clear();
        }
        let rooms: BTreeSet<String> = house
            .floors
            .iter()
            .flat_map(|f| &f.rooms)
            .filter(|r| rooms.iter().any(|id| id == r.id.as_str()))
            .map(|r| r.id.as_str().to_owned())
            .collect();
        let mut out = Self {
            floors: mask,
            rooms,
            entities: HashSet::new(),
        };
        for (fi, f) in house.floors.iter().enumerate() {
            let floor = out.floor(fi);
            for r in &f.rooms {
                if floor || out.rooms.contains(r.id.as_str()) {
                    out.entities.extend(room_entities(r));
                }
            }
            for o in &f.objects {
                if let Some(e) = &o.entity
                    && (floor || out.object_room_hidden(f, o.pos.0, o.pos.1))
                {
                    out.entities.insert(e.to_ref());
                }
            }
            // door and window contacts: of a hidden floor, or of a wall that only hidden
            // rooms touch (their alerts go too)
            for w in &f.walls {
                let (Some(&a), Some(&b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to)) else {
                    continue;
                };
                let (a, b) = (glam::Vec2::from(a), glam::Vec2::from(b));
                let dir = (b - a).normalize_or_zero();
                let normal = glam::Vec2::new(-dir.y, dir.x) * 0.3;
                for op in &w.openings {
                    let Some(e) = &op.contact else { continue };
                    let c = a + dir * (op.offset + op.width / 2.0);
                    let sides =
                        [c + normal, c - normal].map(|p| floorlight_house::rooms::room_at(f, p));
                    let hidden_side = |r: Option<&floorlight_house::Room>| {
                        r.is_none_or(|r| out.rooms.contains(r.id.as_str()))
                    };
                    let room_only =
                        sides.iter().any(Option::is_some) && sides.iter().all(|r| hidden_side(*r));
                    if floor || room_only {
                        out.entities.insert(e.to_ref());
                    }
                }
            }
        }
        out
    }

    /// A stamp that changes with the filter (caches key on it; 0 when nothing is hidden).
    pub fn generation(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        if self.is_empty() {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.floors.hash(&mut h);
        self.rooms.hash(&mut h);
        h.finish() | 1
    }

    /// Nothing is hidden.
    pub fn is_empty(&self) -> bool {
        self.floors.is_empty() && self.rooms.is_empty()
    }

    /// Floor `i` is hidden.
    pub fn floor(&self, i: usize) -> bool {
        self.floors.get(i).copied().unwrap_or(false)
    }

    /// The room with id `id` is hidden (not its floor).
    pub fn room(&self, id: &str) -> bool {
        self.rooms.contains(id)
    }

    /// The point `(x, y)` of floor `f` lies in a hidden room.
    fn object_room_hidden(&self, f: &Floor, x: f32, y: f32) -> bool {
        !self.rooms.is_empty()
            && floorlight_house::rooms::room_at(f, glam::Vec2::new(x, y))
                .is_some_and(|r| self.rooms.contains(r.id.as_str()))
    }

    /// The object at `(x, y)` of floor `fi` of `house` is hidden (its floor or its room).
    pub fn point(&self, house: &House, fi: usize, x: f32, y: f32) -> bool {
        self.floor(fi)
            || house
                .floors
                .get(fi)
                .is_some_and(|f| self.object_room_hidden(f, x, y))
    }

    /// The entity belongs to a hidden floor or room (an object's, a room sensor's).
    pub fn entity(&self, e: &EntityRef) -> bool {
        self.entities.contains(e)
    }

    /// What the 3D view, its overlays and presence are built from: `house` without the
    /// rooms and objects of hidden floors and without hidden rooms and their objects.
    /// Floors stay (indices are kept; their meshes are hidden through the floor
    /// visibility) and so do walls, which hidden rooms share with shown ones. `None` when
    /// nothing is hidden.
    pub fn display_house(&self, house: &House) -> Option<House> {
        if self.is_empty() {
            return None;
        }
        let mut h = house.clone();
        for (fi, f) in h.floors.iter_mut().enumerate() {
            if self.floor(fi) {
                f.rooms.clear();
                f.objects.clear();
                continue;
            }
            if self.rooms.is_empty() {
                continue;
            }
            let keep: Vec<bool> = f
                .objects
                .iter()
                .map(|o| !self.object_room_hidden(f, o.pos.0, o.pos.1))
                .collect();
            let mut k = keep.iter();
            f.objects.retain(|_| k.next().copied().unwrap_or(true));
            f.rooms.retain(|r| !self.rooms.contains(r.id.as_str()));
        }
        // the walls stay; the contacts of hidden rooms' doors and windows lose their marker
        for f in &mut h.floors {
            for op in f.walls.iter_mut().flat_map(|w| &mut w.openings) {
                if op
                    .contact
                    .as_ref()
                    .is_some_and(|e| self.entity(&e.to_ref()))
                {
                    op.contact = None;
                }
            }
        }
        Some(h)
    }

    /// Per floor index: hidden (empty when none is).
    pub fn floor_mask(&self) -> &[bool] {
        &self.floors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> House {
        let mut h =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut upper = h.floors[0].clone();
        upper.id = floorlight_house::FloorId::from("og");
        upper.rooms[0].id = floorlight_house::RoomId::from("r2");
        for o in &mut upper.objects {
            o.entity = Some(floorlight_house::Entity("light.upper".into()));
        }
        h.floors.push(upper);
        h
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn ids_round_trip() {
        assert_eq!(parse_ids(" a, ,b "), ids(&["a", "b"]));
        assert_eq!(ids_text(&ids(&["a", "b"])), "a,b");
        assert!(parse_ids("").is_empty());
    }

    /// Review focus 4: ids of another house or deleted ones change nothing.
    #[test]
    fn unknown_hidden_ids_are_ignored() {
        let h = Hidden::resolve(&house(), &ids(&["attic"]), &ids(&["gone"]));
        assert!(h.is_empty());
        assert_eq!(h, Hidden::default());
    }

    #[test]
    fn hidden_floor_hides_its_entities() {
        let h = Hidden::resolve(&house(), &ids(&["og"]), &[]);
        assert!(h.floor(1) && !h.floor(0));
        assert!(h.entity(&EntityRef::new(
            floorlight_protocol::SourceId(0),
            "light.upper"
        )));
        assert!(!h.entity(&EntityRef::new(
            floorlight_protocol::SourceId(0),
            "light.demo"
        )));
    }

    #[test]
    fn hidden_floor_empties_its_display_floor() {
        let house = house();
        let d = Hidden::resolve(&house, &ids(&["og"]), &[])
            .display_house(&house)
            .unwrap();
        assert_eq!(d.floors.len(), 2, "indices stay");
        assert!(d.floors[1].objects.is_empty() && d.floors[1].rooms.is_empty());
        assert_eq!(d.floors[0], house.floors[0]);
    }

    #[test]
    fn hiding_every_floor_hides_none() {
        let h = Hidden::resolve(&house(), &ids(&["eg", "og"]), &[]);
        assert!(!h.floor(0) && !h.floor(1));
    }

    #[test]
    fn hidden_room_drops_its_objects_from_the_display_house() {
        let house = house();
        let h = Hidden::resolve(&house, &[], &ids(&["r1"]));
        assert!(h.room("r1"));
        assert!(h.point(&house, 0, 4.2, 3.2));
        assert!(!h.point(&house, 1, 4.2, 3.2));
        let d = h.display_house(&house).unwrap();
        assert!(d.floors[0].objects.is_empty());
        assert!(d.floors[0].rooms.is_empty(), "its label and badge go too");
        assert_eq!(d.floors[0].walls.len(), house.floors[0].walls.len());
        assert_eq!(d.floors[1].objects.len(), house.floors[1].objects.len());
        assert!(h.entity(&EntityRef::new(
            floorlight_protocol::SourceId(0),
            "light.demo"
        )));
        assert!(Hidden::default().display_house(&house).is_none());
    }

    /// A window that only a hidden room has: its contact (and so its alert) is hidden.
    #[test]
    fn contact_of_a_hidden_room_wall_is_hidden() {
        let mut house = house();
        house.floors[0].walls[1].openings[0].contact =
            Some(floorlight_house::Entity("binary_sensor.win".into()));
        let win = EntityRef::new(floorlight_protocol::SourceId(0), "binary_sensor.win");
        let h = Hidden::resolve(&house, &[], &ids(&["r1"]));
        assert!(h.entity(&win));
        let d = h.display_house(&house).unwrap();
        assert!(
            d.floors[0].walls[1].openings[0].contact.is_none(),
            "no marker"
        );
        assert!(!Hidden::resolve(&house, &[], &ids(&["r2"])).entity(&win));
    }
}
