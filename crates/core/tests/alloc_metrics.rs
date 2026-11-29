//! Frame metrics are recorded every frame, so they must not allocate either.
//! (A separate test binary: dhat allows one profiler per process. It runs without the
//! libtest harness, `harness = false`: dhat counts every thread, and the harness thread
//! allocated now and then while the test ran, which made it flaky on CI.)

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

fn main() {
    metrics_do_not_allocate();
    println!("metrics_do_not_allocate ... ok");
}

fn metrics_do_not_allocate() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let mut stats = floorlight_core::FrameStats::new();
    let mut probe = floorlight_core::LatencyProbe::new();
    let before = dhat::HeapStats::get();
    for i in 0..10_000u64 {
        stats.record_ms((i % 400) as f32 * 0.3);
        probe.mark_input(i * 1000);
        probe.mark_ws(i * 1000 + 10);
        probe.on_present(i * 1000 + 900);
    }
    let p = stats.percentile(95.0) + probe.input_to_present.percentile(99.0);
    let after = dhat::HeapStats::get();
    dhat::assert_eq!(after.total_blocks, before.total_blocks);
    assert!(p > 0.0);
}
