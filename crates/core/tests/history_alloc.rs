//! The history store's memory: the cap (ADR 0038) and allocation-free recording (P4.4.1).

use floorlight_core::history::*;
use floorlight_protocol::{EntityRef, SourceId};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[test]
fn cap_is_asserted_and_record_does_not_allocate() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let before = dhat::HeapStats::get().curr_bytes;
    let mut h = HistoryStore::new();
    let ids: Vec<SeriesId> = (0..MAX_SERIES)
        .map(|i| {
            h.bind(&EntityRef::new(SourceId(0), &format!("sensor.s{i:03}")))
                .unwrap()
        })
        .collect();
    let t0 = 1_795_953_600.0;
    for m in 0..MINUTES as u32 {
        for &s in &ids {
            h.record(s, t0 + f64::from(m) * 60.0, m as f32);
        }
    }
    let heap = h.heap_bytes();
    let measured = dhat::HeapStats::get().curr_bytes - before;
    // the ids of the test itself are inside the measurement too
    let ids_bytes = ids.capacity() * std::mem::size_of::<SeriesId>();
    let measured = measured - ids_bytes;

    // 10 000 records on bound series: no allocation
    let blocks = dhat::HeapStats::get().total_blocks;
    for i in 0..10_000u32 {
        let s = ids[(i as usize) % ids.len()];
        h.record(s, t0 + 86_400.0 + f64::from(i), i as f32);
    }
    let after = dhat::HeapStats::get().total_blocks;
    dhat::assert!(heap <= HISTORY_CAP_BYTES, "{heap} > {HISTORY_CAP_BYTES}");
    dhat::assert!(
        measured <= HISTORY_CAP_BYTES,
        "dhat: {measured} > {HISTORY_CAP_BYTES}"
    );
    dhat::assert_eq!(after, blocks);
}
