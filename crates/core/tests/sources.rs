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
