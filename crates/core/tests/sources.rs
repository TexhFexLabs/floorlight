//! Several upstream sources in one core (P7.8.2): another HA instance or a poll source
//! never disturbs the primary's entities, and the primary's snapshot keeps theirs.

use floorlight_core::{Core, HaEvents};
use floorlight_protocol::{EntityDiff, EntityRef, EntityState, ServerMsg, SourceId};

fn st(s: &str) -> EntityState {
    EntityState {
        state: s.into(),
        attributes: vec![],
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn add(source: u16, id: &str, s: &str) -> EntityDiff {
    EntityDiff::Add {
        id: EntityRef::new(SourceId(source), id),
        state: st(s),
    }
}

fn primary(core: &mut Core, diffs: &[EntityDiff], snapshot: bool) -> Vec<ServerMsg> {
    let mut out = Vec::new();
    core.on_ha(
        HaEvents {
            diffs,
            snapshot_complete: snapshot,
            results: &[],
            state: None,
            events: &[],
            location: None,
        },
        &mut out,
    );
    out
}

#[test]
fn snapshot_of_one_source_keeps_the_other() {
    let mut core = Core::new();
    primary(&mut core, &[add(0, "light.a", "on")], true);
    let mut out = Vec::new();
    core.on_source(
        SourceId(2),
        &[add(2, "sensor.cpu", "12"), add(2, "sensor.mem", "40")],
        true,
        &[],
        &mut out,
    );
    assert_eq!(core.entity_count(), 3);
    // a source snapshot goes out as a delta, never as a client snapshot
    assert!(
        out.iter().all(|m| !matches!(m, ServerMsg::Snapshot { .. })),
        "{out:?}"
    );
    // the second snapshot of source 2 drops sensor.mem: a Remove for it only
    out.clear();
    core.on_source(
        SourceId(2),
        &[add(2, "sensor.cpu", "13")],
        true,
        &[],
        &mut out,
    );
    let ServerMsg::EntityDelta(d) = &out[0] else {
        panic!("{out:?}")
    };
    assert!(
        d.iter()
            .any(|x| matches!(x, EntityDiff::Remove { id } if id.id.as_str() == "sensor.mem"))
    );
    assert!(d.iter().all(|x| x.id().source == SourceId(2)), "{d:?}");
    assert!(
        core.entity(&EntityRef::new(SourceId(0), "light.a"))
            .is_some()
    );
    // a new primary session keeps source 2's entities, and its client snapshot carries them
    let out = primary(&mut core, &[add(0, "light.b", "off")], true);
    assert!(
        core.entity(&EntityRef::new(SourceId(2), "sensor.cpu"))
            .is_some()
    );
    assert!(
        core.entity(&EntityRef::new(SourceId(0), "light.a"))
            .is_none()
    );
    let ServerMsg::Snapshot { entities } = out
        .iter()
        .find(|m| matches!(m, ServerMsg::Snapshot { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert!(entities.iter().any(|(id, _)| id.source == SourceId(2)));
}

#[test]
fn source_ignores_diffs_of_other_sources() {
    let mut core = Core::new();
    let mut out = Vec::new();
    core.on_source(
        SourceId(2),
        &[add(0, "light.a", "on")],
        false,
        &[],
        &mut out,
    );
    assert_eq!(
        core.entity_count(),
        0,
        "a source only writes its own entities"
    );
}

/// Review I1: the picker list carries the other sources' entities, named by their source.
#[test]
fn entity_list_includes_other_sources() {
    let mut core = Core::new();
    core.set_source_names(vec![(SourceId(4), "Glances".into())]);
    let mut out = Vec::new();
    core.on_source(
        SourceId(4),
        &[add(4, "sensor.zima_cpu", "12")],
        true,
        &[],
        &mut out,
    );
    out.clear();
    let registry = vec![floorlight_protocol::EntityInfo {
        id: EntityRef::new(SourceId(0), "light.a"),
        name: "A".into(),
        device: None,
        device_id: None,
        platform: None,
        category: None,
        hidden: false,
        area: None,
    }];
    core.on_entity_list(1, Ok(registry), &mut out);
    let ServerMsg::EntityList { entities, .. } = &out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(entities.len(), 2);
    let cpu = entities
        .iter()
        .find(|e| e.id.source == SourceId(4))
        .unwrap();
    assert_eq!(cpu.device.as_deref(), Some("Glances"));
}

/// Review I2: a source that went away shows its entities as unavailable, not stale.
#[test]
fn lost_source_marks_its_entities_unavailable() {
    let mut core = Core::new();
    primary(&mut core, &[add(0, "light.a", "on")], true);
    let mut out = Vec::new();
    core.on_source(
        SourceId(2),
        &[add(2, "light.office", "on")],
        true,
        &[],
        &mut out,
    );
    out.clear();
    core.mark_unavailable(SourceId(2), 1_800_000_000.0, &mut out);
    let office = core
        .entity(&EntityRef::new(SourceId(2), "light.office"))
        .unwrap();
    assert_eq!(&*office.state, "unavailable");
    // quality Q-CORE-2: the alert grace time counts from the loss, not the last change
    assert_eq!(office.last_changed, 1_800_000_000.0);
    assert_eq!(office.last_updated, 1_800_000_000.0);
    assert_eq!(
        &*core
            .entity(&EntityRef::new(SourceId(0), "light.a"))
            .unwrap()
            .state,
        "on"
    );
    assert!(matches!(&out[0], ServerMsg::EntityDelta(d) if d.len() == 1));
    // a second call changes nothing and sends nothing
    out.clear();
    core.mark_unavailable(SourceId(2), 1_800_000_060.0, &mut out);
    assert!(out.is_empty());
}
