//! The command palette's index and scoring (P8.5.3, plan decision D19).

mod common;

use common::*;
use floorlight_ui::I18n;
use floorlight_ui::search::{Kind, SearchIndex, Target, fold, score};

#[test]
fn prefix_beats_subsequence() {
    let p = score("kuc", &fold("Küche")).unwrap();
    let s = score("kuc", &fold("Kleiner Kuchen-Schrank")).unwrap();
    let sub = score("kce", &fold("Küche")).unwrap();
    assert!(p > s, "a prefix ({p}) beats a later word start ({s})");
    assert!(p > sub, "a prefix ({p}) beats a scattered match ({sub})");
    assert_eq!(score("xyz", &fold("Küche")), None);
}

#[test]
fn umlauts_fold() {
    assert_eq!(fold("Küche Öl Straße"), "kuche ol strasse");
    assert!(score(&fold("kuche"), &fold("Küche")).is_some());
    assert!(score(&fold("küche"), &fold("Kuche")).is_some());
}

fn index_for(house: &floorlight_house::House) -> SearchIndex {
    let replica = floorlight_core::Replica::new();
    let mut idx = SearchIndex::default();
    idx.ensure(
        1,
        house,
        &Default::default(),
        &replica,
        &I18n::new("en"),
        true,
    );
    idx
}

#[test]
fn room_ranks_before_entity_on_tie() {
    // a room and an object with the same name
    let house = house_with_objects(
        r#"Object(id: "living", kind: Box, pos: (1.0, 1.0, 0.0), yaw: 0.0, size: (1.0, 1.0, 1.0)),"#,
    );
    let room = house.floors[0].rooms[0].name.clone();
    let idx = index_for(&house);
    let q = fold(&room);
    let hits = idx.query(&q);
    assert!(!hits.is_empty(), "{room}");
    assert_eq!(
        hits[0].kind,
        Kind::Room,
        "{:?}",
        hits.iter().map(|h| (&h.label, h.kind)).collect::<Vec<_>>()
    );
}

#[test]
fn settings_pages_are_indexed() {
    let idx = index_for(&minimal_house());
    let hits = idx.query(&fold("hub"));
    assert!(
        hits.iter().any(|h| matches!(
            h.target,
            Target::Page(floorlight_ui::app::page::Page::Settings(
                floorlight_ui::panels::settings::Tab::Hub
            ))
        )),
        "{:?}",
        hits.iter().map(|h| &h.label).collect::<Vec<_>>()
    );
}

#[test]
fn index_rebuilds_on_house_rev_only() {
    let house = minimal_house();
    let replica = floorlight_core::Replica::new();
    let i18n = I18n::new("en");
    let mut idx = SearchIndex::default();
    assert!(idx.ensure(1, &house, &Default::default(), &replica, &i18n, true));
    assert!(
        !idx.ensure(1, &house, &Default::default(), &replica, &i18n, true),
        "same revision"
    );
    assert!(
        idx.ensure(2, &house, &Default::default(), &replica, &i18n, true),
        "a new house revision"
    );
    assert_eq!(idx.builds(), 2);
}

#[test]
fn at_most_50_results() {
    let mut extra = String::new();
    for i in 0..80 {
        extra.push_str(&format!(
            r#"Object(id: "box{i}", kind: Box, pos: (1.0, 1.0, 0.0), yaw: 0.0, size: (1.0, 1.0, 1.0)),"#
        ));
    }
    let idx = index_for(&house_with_objects(&extra));
    assert_eq!(idx.query("box").len(), 50);
}

/// P8.12.3: "Pair a device" is in the palette for admins only.
#[test]
fn pair_entry_admin_only() {
    let house = minimal_house();
    let replica = floorlight_core::Replica::new();
    for (admin, expected) in [(true, true), (false, false)] {
        let mut idx = SearchIndex::default();
        idx.ensure(
            1,
            &house,
            &Default::default(),
            &replica,
            &I18n::new("en"),
            admin,
        );
        let hits = idx.query(&fold("pair"));
        assert_eq!(
            hits.iter().any(|h| h.target == Target::PairDevice),
            expected,
            "admin {admin}: {:?}",
            hits.iter().map(|h| &h.label).collect::<Vec<_>>()
        );
    }
}

/// P10.6.3: hidden rooms, their objects and entities are not found.
#[test]
fn hidden_room_is_not_found() {
    let house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    let hidden = floorlight_ui::hidden::Hidden::resolve(&house, &[], &["r1".to_owned()]);
    let replica = floorlight_core::Replica::new();
    let mut idx = SearchIndex::default();
    idx.ensure(1, &house, &hidden, &replica, &I18n::new("en"), true);
    assert!(idx.query("living").is_empty());
    assert!(idx.query("lamp1").is_empty());
    // shown again after the filter changes
    assert!(idx.ensure(
        1,
        &house,
        &Default::default(),
        &replica,
        &I18n::new("en"),
        true
    ));
    assert!(!idx.query("living").is_empty());
}
