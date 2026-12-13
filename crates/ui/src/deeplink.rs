//! Deep links against the house (ADR 0073): what a parsed
//! [`floorlight_core::deeplink::DeepLink`] points at. Pure; the shell routes the result
//! (switch page, floor, frame the room, open the object's panel, apply the view).

use floorlight_core::deeplink::{DeepLink, DeepPage};
use floorlight_house::{House, ObjectId, RoomId};

/// Where a deep link leads in this house. Fields that did not resolve are `None`; the
/// unresolved names are in `missing` (for a notice).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeepTarget {
    /// The page to show: the link's `page`, else the 3D view when a room, entity or
    /// view was named, else `None` (leave the page as it is).
    pub page: Option<DeepPage>,
    /// The floor to show (index into `house.floors`).
    pub floor: Option<usize>,
    /// The room to frame.
    pub room: Option<RoomId>,
    /// The object whose detail panel opens (bound to the link's `show` entity).
    pub object: Option<ObjectId>,
    /// The saved view to apply (index into `house.views`).
    pub view: Option<usize>,
    /// Names from the link that the house does not know (`room`, `show`, `view`).
    pub missing: Vec<&'static str>,
}

/// Resolves `link` against `house`.
///
/// - `room`: a room id, else a room name (case-insensitive); its floor becomes the floor.
/// - `show`: the first object bound to that entity; its floor wins over the room's.
/// - `view`: a view name (case-insensitive); its floor is used when nothing else chose
///   one.
pub fn resolve(house: &House, link: &DeepLink) -> DeepTarget {
    let mut t = DeepTarget::default();
    if let Some(want) = &link.room {
        let hit = find_room(house, |r| r.id.as_str() == want.as_str())
            .or_else(|| find_room(house, |r| r.name.eq_ignore_ascii_case(want)));
        match hit {
            Some((fi, id)) => {
                t.floor = Some(fi);
                t.room = Some(id);
            }
            None => t.missing.push("room"),
        }
    }
    if let Some(want) = &link.show {
        let hit = house.floors.iter().enumerate().find_map(|(fi, f)| {
            f.objects
                .iter()
                .find(|o| {
                    o.entity
                        .as_ref()
                        .is_some_and(|e| e.0.as_ref() == want.as_str())
                })
                .map(|o| (fi, o.id.clone()))
        });
        match hit {
            Some((fi, id)) => {
                t.floor = Some(fi);
                t.object = Some(id);
            }
            None => t.missing.push("show"),
        }
    }
    if let Some(want) = &link.view {
        match house
            .views
            .iter()
            .position(|v| v.name.eq_ignore_ascii_case(want))
        {
            Some(vi) => {
                t.view = Some(vi);
                if t.floor.is_none() {
                    t.floor = house
                        .floors
                        .iter()
                        .position(|f| f.id == house.views[vi].floor);
                }
            }
            None => t.missing.push("view"),
        }
    }
    let named = t.room.is_some() || t.object.is_some() || t.view.is_some();
    t.page = link.page.or(named.then_some(DeepPage::Scene3d));
    t
}

fn find_room(
    house: &House,
    pred: impl Fn(&floorlight_house::Room) -> bool,
) -> Option<(usize, RoomId)> {
    house
        .floors
        .iter()
        .enumerate()
        .find_map(|(fi, f)| f.rooms.iter().find(|r| pred(r)).map(|r| (fi, r.id.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_house::{Entity, Floor, FloorId, Object, ObjectKind, Room, View};

    fn object(id: &str, entity: &str) -> Object {
        Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id: id.into(),
            kind: ObjectKind::Box,
            pos: (0.0, 0.0, 0.0),
            yaw: 0.0,
            size: (0.1, 0.1, 0.1),
            entity: Some(Entity(entity.into())),
            overlay: None,
            fov: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            server: None,
            targets: Vec::new(),
            look: None,
        }
    }

    fn room(id: &str, name: &str) -> Room {
        Room {
            power: None,
            scenes: Vec::new(),
            vacuum_segment: None,
            id: id.into(),
            name: name.into(),
            boundary: Vec::new(),
            climate: None,
            occupancy: None,
            outdoor: false,
        }
    }

    fn floor(id: &str, rooms: Vec<Room>, objects: Vec<Object>) -> Floor {
        Floor {
            underlay: None,
            voids: Vec::new(),
            id: id.into(),
            name: id.into(),
            elevation: 0.0,
            height: 2.5,
            nodes: Default::default(),
            walls: Vec::new(),
            rooms,
            objects,
            measurements: Vec::new(),
            roof: None,
        }
    }

    fn house() -> House {
        House {
            area_map: Vec::new(),
            energy: None,
            people: Vec::new(),
            schema: floorlight_house::model::SCHEMA_VERSION,
            name: "t".into(),
            north_deg: 0.0,
            units: Default::default(),
            floors: vec![
                floor(
                    "eg",
                    vec![room("r1", "Kitchen")],
                    vec![object("o1", "light.kitchen")],
                ),
                floor(
                    "og",
                    vec![room("r2", "Bath")],
                    vec![object("o2", "2:sensor.co2")],
                ),
            ],
            views: vec![View {
                name: "Upstairs".into(),
                floor: FloorId::from("og"),
                target: (0.0, 0.0, 0.0),
                yaw: 0.0,
                pitch: 0.0,
                dist: 5.0,
                home: false,
            }],
            triggers: Vec::new(),
        }
    }

    fn link(q: &str) -> DeepLink {
        DeepLink::parse(q).unwrap()
    }

    #[test]
    fn room_by_id_or_name_picks_its_floor_and_the_3d_page() {
        let h = house();
        for q in ["?room=r2", "?room=bath"] {
            let t = resolve(&h, &link(q));
            assert_eq!(t.floor, Some(1), "{q}");
            assert_eq!(t.room, Some(RoomId::from("r2")));
            assert_eq!(t.page, Some(DeepPage::Scene3d));
            assert!(t.missing.is_empty());
        }
    }

    #[test]
    fn entity_opens_its_object_and_its_floor_wins() {
        let t = resolve(&house(), &link("?room=r1&show=2%3Asensor.co2"));
        assert_eq!(t.object, Some(ObjectId::from("o2")));
        assert_eq!(t.room, Some(RoomId::from("r1")));
        assert_eq!(t.floor, Some(1));
    }

    #[test]
    fn view_sets_the_floor_only_when_nothing_else_did() {
        let h = house();
        let t = resolve(&h, &link("?view=upstairs"));
        assert_eq!((t.view, t.floor), (Some(0), Some(1)));
        let t = resolve(&h, &link("?view=Upstairs&room=r1"));
        assert_eq!((t.view, t.floor), (Some(0), Some(0)));
    }

    #[test]
    fn explicit_page_wins_and_unknown_names_are_reported() {
        let t = resolve(
            &house(),
            &link("?page=dashboard&room=nope&show=light.x&view=v"),
        );
        assert_eq!(t.page, Some(DeepPage::Dashboard));
        assert_eq!(t.missing, vec!["room", "show", "view"]);
        assert_eq!(
            (t.floor, t.room, t.object, t.view),
            (None, None, None, None)
        );
    }

    #[test]
    fn empty_link_changes_nothing() {
        assert_eq!(
            resolve(&house(), &DeepLink::default()),
            DeepTarget::default()
        );
    }
}
