//! Outdoor areas (P9.3, ADR 0051): counted apart from the rooms, listed under their own
//! heading, and otherwise rooms (tag, climate, heatmap).

mod common;

use common::*;
use floorlight_house::{Entity, House, Object, ObjectKind, RoomClimate};

/// The minimal house with a terrace in front of its door (an outdoor room without walls)
/// and a chair on it.
fn terrace_house() -> House {
    let mut house = minimal_house();
    let f = &mut house.floors[0];
    f.nodes.insert("t1".into(), (5.0, -2.5));
    f.nodes.insert("t2".into(), (0.0, -2.5));
    let mut terrace = f.rooms[0].clone();
    terrace.id = "terrace".into();
    terrace.name = "Terrace".into();
    terrace.boundary = ["t2", "t1", "n2", "n1"].map(Into::into).to_vec();
    terrace.outdoor = true;
    f.rooms.push(terrace);
    let sofa = f.objects[1].clone();
    f.objects.push(Object {
        id: "chair".into(),
        kind: ObjectKind::Box,
        pos: (2.0, -1.2, 0.0),
        yaw: 0.0,
        size: (0.5, 0.5, 0.9),
        ..sofa
    });
    house
}

#[test]
fn title_counts_rooms_and_outdoor_areas_apart() {
    for (lang, want) in [
        ("en", "1 room · 1 outdoor area"),
        ("de", "1 Raum · 1 Außenbereich"),
    ] {
        let (mut shell, _s, mut host) = shell_with(terrace_house(), (1920, 1080), vec![], lang);
        settle(&mut shell, &mut host);
        let out = shell.ui_pass_for_test(64, &mut host);
        let t = texts(&out);
        // the eyebrow is set in capitals
        let want = want.to_uppercase();
        assert!(t.iter().any(|t| t.ends_with(&want)), "{lang}: {t:?}");
    }
    // without outdoor areas the title is as before
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t.ends_with("· 1 ROOM")), "{t:?}");
    assert!(!t.iter().any(|t| t.contains("OUTDOOR")), "{t:?}");
}

#[test]
fn room_counts_leave_out_outdoor_areas() {
    let house = terrace_house();
    assert_eq!(
        floorlight_ui::scene_chrome::room_counts(&house, None),
        (1, 1)
    );
    assert_eq!(
        floorlight_ui::scene_chrome::room_counts(&house, Some(0)),
        (1, 1)
    );
    assert_eq!(
        floorlight_ui::scene_chrome::room_counts(&minimal_house(), None),
        (1, 0)
    );
}

#[test]
fn object_list_puts_outdoor_areas_under_their_own_heading() {
    let (mut shell, _s, mut host) = shell_with(terrace_house(), (1920, 1080), vec![], "en");
    shell.set_page(floorlight_ui::app::page::Page::List, &mut host);
    settle(&mut shell, &mut host);
    shell.ui_pass_for_test(40, &mut host);
    let out = shell.ui_pass_for_test(56, &mut host);
    let t = texts(&out);
    let at = |s: &str| {
        t.iter()
            .position(|x| x.starts_with(s))
            .unwrap_or_else(|| panic!("no {s:?} in {t:?}"))
    };
    // the room first, then the heading, then the terrace
    assert!(at("Living · 2") < at("OUTDOORS"), "{t:?}");
    assert!(at("OUTDOORS") < at("Terrace · 1"), "{t:?}");
    let house = terrace_house();
    let replica = floorlight_core::Replica::new();
    let rows = floorlight_ui::lists::object_rows(&house, &replica, "");
    let chair = rows.iter().find(|r| r.id.as_str() == "chair").unwrap();
    assert_eq!(chair.room, Some("Terrace"));
    assert!(chair.outdoor);
}

/// O2: an outdoor room's climate sensors give it a tag with values, like a room.
#[test]
fn outdoor_room_gets_a_climate_tag() {
    let mut house = terrace_house();
    house.floors[0].rooms[1].climate = Some(RoomClimate {
        temperature: Some(Entity("sensor.terrace_t".into())),
        ..Default::default()
    });
    let set = floorlight_ui::overlay::OverlaySet::from_house(
        &house,
        &floorlight_ui::devices::DeviceRegistry::builtin(),
    );
    assert!(
        set.iter().any(|(_, w)| w
            .entities()
            .iter()
            .any(|e| e.id.as_str() == "sensor.terrace_t")),
        "no tag binds the terrace sensor"
    );
}
