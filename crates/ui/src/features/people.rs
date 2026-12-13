//! People in rooms (1.3, ADR 0067): each person of the house file (`person.*` or
//! `device_tracker.*`) is placed in a room by an area sensor (Bermuda, ESPresense:
//! `sensor.*_area` names the room), with home / away / zone as the fallback. Markers with
//! initials stand in their room; several people in one room spread around its label
//! point. HA areas are never read (SPEC §9): the value is matched against the house's
//! own rooms and the house's `area_map`.

use floorlight_core::Replica;
use floorlight_house::House;
use floorlight_protocol::EntityRef;
use glam::Vec2;

/// Markers in one room stand on a circle of this radius around its label point.
pub const SPREAD_M: f32 = 0.45;

/// Where a person is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// In a room of the house: floor index, room index.
    Room { floor: usize, room: usize },
    /// At home, room unknown.
    Home,
    /// Away; `Some(zone)` when HA names a zone ("Work").
    Away(Option<String>),
    /// Unavailable or unknown.
    Unknown,
}

/// One person and where they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPlace {
    pub entity: EntityRef,
    /// The friendly name, else the entity's object id.
    pub name: String,
    /// One or two capital letters for the marker.
    pub initials: String,
    pub place: Place,
}

/// "Alex Smith" → "AS", "alex" → "A", "" → "?".
pub fn initials(name: &str) -> String {
    let mut out: String = name
        .split(|c: char| c.is_whitespace() || c == '_' || c == '-')
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if out.is_empty() {
        out.push('?');
    }
    out
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// The room an area value names: the house's `area_map` first, then a room id or a room
/// name (case-insensitive).
pub fn room_for_area(house: &House, value: &str) -> Option<(usize, usize)> {
    let v = norm(value);
    if v.is_empty() {
        return None;
    }
    let find_id = |id: &floorlight_house::RoomId| {
        house
            .floors
            .iter()
            .enumerate()
            .find_map(|(fi, f)| f.rooms.iter().position(|r| r.id == *id).map(|ri| (fi, ri)))
    };
    if let Some((_, room)) = house.area_map.iter().find(|(k, _)| norm(k) == v) {
        return find_id(room);
    }
    house.floors.iter().enumerate().find_map(|(fi, f)| {
        f.rooms
            .iter()
            .position(|r| norm(r.id.as_str()) == v || norm(&r.name) == v)
            .map(|ri| (fi, ri))
    })
}

fn usable(state: &str) -> bool {
    !matches!(state, "" | "unknown" | "unavailable" | "none" | "None")
}

/// Every person of the house and where they are now.
pub fn locate(house: &House, replica: &Replica) -> Vec<PersonPlace> {
    house
        .people
        .iter()
        .map(|p| {
            let entity = p.entity.to_ref();
            let view = replica.view(&entity);
            let name = match view
                .and_then(|s| floorlight_protocol::attr(&s.attributes, "friendly_name"))
            {
                Some(floorlight_protocol::AttrValue::Str(n)) if !n.trim().is_empty() => {
                    n.trim().to_owned()
                }
                _ => {
                    let id = entity.id.as_str();
                    id.split_once('.').map_or(id, |(_, o)| o).replace('_', " ")
                }
            };
            let state = view.map(|s| s.state.trim().to_owned()).unwrap_or_default();
            let area_room = p
                .area
                .as_ref()
                .and_then(|a| replica.view(&a.to_ref()))
                .filter(|s| usable(&s.state))
                .and_then(|s| room_for_area(house, &s.state));
            let place = match (state.as_str(), area_room) {
                // HA says away: a stale area sensor does not keep them in a room
                ("not_home", _) => Place::Away(None),
                (_, Some((floor, room))) => Place::Room { floor, room },
                ("home", None) => Place::Home,
                (s, None) if usable(s) => Place::Away(Some(s.to_owned())),
                _ => Place::Unknown,
            };
            PersonPlace {
                initials: initials(&name),
                entity,
                name,
                place,
            }
        })
        .collect()
}

/// Where each person in a room stands (floor coordinates), in the order of `places`;
/// `None` for people not in a room. The n people of one room spread evenly on a circle
/// around its label point (one person: on it).
pub fn marker_spots(house: &House, places: &[PersonPlace]) -> Vec<Option<(usize, Vec2)>> {
    let key = |p: &PersonPlace| match p.place {
        Place::Room { floor, room } => Some((floor, room)),
        _ => None,
    };
    places
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (floor, room) = key(p)?;
            let f = house.floors.get(floor)?;
            let centre = floorlight_house::rooms::label_point(f, f.rooms.get(room)?)?;
            let mates: Vec<usize> = places
                .iter()
                .enumerate()
                .filter(|(_, q)| key(q) == Some((floor, room)))
                .map(|(j, _)| j)
                .collect();
            if mates.len() < 2 {
                return Some((floor, centre));
            }
            let k = mates.iter().position(|&j| j == i)?;
            let a = std::f32::consts::TAU * k as f32 / mates.len() as f32;
            Some((floor, centre + Vec2::from_angle(a) * SPREAD_M))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use floorlight_house::{Entity, Person, from_ron_str};
    use floorlight_protocol::{AttrValue, EntityState, ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, name: Option<&str>) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: name
                .map(|n| vec![("friendly_name".into(), AttrValue::Str(n.into()))])
                .unwrap_or_default(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn house() -> House {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        h.people = vec![
            Person {
                entity: Entity("person.alex".into()),
                area: Some(Entity("sensor.alex_phone_area".into())),
            },
            Person {
                entity: Entity("person.sam".into()),
                area: Some(Entity("sensor.sam_watch_area".into())),
            },
            Person {
                entity: Entity("device_tracker.kim".into()),
                area: None,
            },
        ];
        h.area_map = vec![("Wohnzimmer".into(), "r1".into())];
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

    #[test]
    fn initials_from_names() {
        assert_eq!(initials("Alex Smith"), "AS");
        assert_eq!(initials("alex"), "A");
        assert_eq!(initials("anna-lena maier mustermann"), "AL");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn area_values_match_the_map_then_room_ids_then_names() {
        let h = house();
        assert_eq!(room_for_area(&h, "Wohnzimmer"), Some((0, 0)));
        assert_eq!(
            room_for_area(&h, " living "),
            Some((0, 0)),
            "name, any case"
        );
        assert_eq!(room_for_area(&h, "R1"), Some((0, 0)), "id, any case");
        assert_eq!(room_for_area(&h, "Garage"), None);
        assert_eq!(room_for_area(&h, ""), None);
    }

    #[test]
    fn people_are_placed_by_area_with_home_away_fallback() {
        let h = house();
        let rep = replica(vec![
            ("person.alex", st("home", Some("Alex Smith"))),
            ("sensor.alex_phone_area", st("Wohnzimmer", None)),
            ("person.sam", st("home", Some("Sam"))),
            ("sensor.sam_watch_area", st("unknown", None)),
            ("device_tracker.kim", st("Work", None)),
        ]);
        let places = locate(&h, &rep);
        assert_eq!(places[0].place, Place::Room { floor: 0, room: 0 });
        assert_eq!(places[0].initials, "AS");
        assert_eq!(places[1].place, Place::Home, "no usable area: home");
        assert_eq!(places[2].place, Place::Away(Some("Work".into())));
        assert_eq!(places[2].name, "kim");
    }

    #[test]
    fn away_wins_over_a_stale_area_and_unknown_stays_unknown() {
        let h = house();
        let rep = replica(vec![
            ("person.alex", st("not_home", None)),
            ("sensor.alex_phone_area", st("living", None)),
            ("person.sam", st("unavailable", None)),
        ]);
        let places = locate(&h, &rep);
        assert_eq!(places[0].place, Place::Away(None));
        assert_eq!(places[1].place, Place::Unknown);
        assert_eq!(places[2].place, Place::Unknown, "not in the replica");
    }

    #[test]
    fn people_in_one_room_spread_around_its_label() {
        let h = house();
        let rep = replica(vec![
            ("person.alex", st("home", None)),
            ("sensor.alex_phone_area", st("living", None)),
            ("person.sam", st("home", None)),
            ("sensor.sam_watch_area", st("living", None)),
            ("device_tracker.kim", st("home", None)),
        ]);
        let places = locate(&h, &rep);
        let spots = marker_spots(&h, &places);
        let centre =
            floorlight_house::rooms::label_point(&h.floors[0], &h.floors[0].rooms[0]).unwrap();
        let (a, b) = (spots[0].unwrap().1, spots[1].unwrap().1);
        assert!((a.distance(centre) - SPREAD_M).abs() < 1e-4);
        assert!(
            (a.distance(b) - 2.0 * SPREAD_M).abs() < 1e-3,
            "opposite sides"
        );
        assert_eq!(spots[2], None, "home without a room: no marker");
    }
}
