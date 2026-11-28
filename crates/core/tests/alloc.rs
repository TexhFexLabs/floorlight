//! The replica's steady-state path must not allocate (ADR 0006, CLAUDE.md).
//!
//! Applying a `Change` for a known entity clones an `Arc<str>` (a refcount bump), merges
//! attributes in place and sets dirty bits. The diffs themselves are built before the
//! measurement, because decoding happens outside the replica.

use std::sync::Arc;

use floorlight_core::{EntityKey, Replica};
use floorlight_protocol::{
    AttrValue, ConnectionState, EntityDiff, EntityRef, EntityState, ServerMsg, SourceId,
};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

fn change(id: &EntityRef, state: &Arc<str>, brightness: f64) -> ServerMsg {
    ServerMsg::EntityDelta(vec![EntityDiff::Change {
        id: id.clone(),
        state: Some(state.clone()),
        set_attrs: vec![("brightness".into(), AttrValue::Num(brightness))],
        remove_attrs: vec![],
        last_changed: Some(brightness),
        last_updated: Some(brightness),
    }])
}

#[test]
fn apply_known_entity_does_not_allocate() {
    let _profiler = dhat::Profiler::builder().testing().build();

    let id = EntityRef::new(SourceId(0), "light.a");
    let on: Arc<str> = Arc::from("on");
    let off: Arc<str> = Arc::from("off");
    let mut replica = Replica::new();
    replica.apply(&ServerMsg::ConnectionState(ConnectionState::Connected), 0);
    let initial = EntityState {
        state: off.clone(),
        attributes: vec![("brightness".into(), AttrValue::Num(0.0))],
        last_changed: 0.0,
        last_updated: 0.0,
    };
    replica.apply(
        &ServerMsg::Snapshot {
            entities: vec![(id.clone(), initial)],
        },
        0,
    );

    let msgs: Vec<ServerMsg> = (0..1000)
        .map(|i| change(&id, if i % 2 == 0 { &on } else { &off }, f64::from(i)))
        .collect();
    let mut dirty: Vec<EntityKey> = Vec::with_capacity(16);

    // warm-up: grows the dirty bitset and any lazily sized buffers once
    replica.apply(&msgs[0], 1);
    replica.drain_dirty(&mut dirty);
    dirty.clear();

    let before = dhat::HeapStats::get();
    for (i, msg) in msgs.iter().enumerate() {
        replica.apply(msg, i as u64);
        replica.tick(i as u64);
        replica.drain_dirty(&mut dirty);
        dirty.clear();
    }
    let after = dhat::HeapStats::get();

    dhat::assert_eq!(after.total_blocks, before.total_blocks);
    assert_eq!(replica.view(&id).map(|s| &*s.state), Some("off"));
}
