//! The `orbit` bench with the fixed sun (P5.2.2): frames that re-render the shadow map are
//! measured separately from the orbit frames.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::args::BenchScenario;
use floorlight_app::bench::{BenchTiming, BenchWaker, run_bench};
use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_protocol::{ConnectionState, ServerMsg};
use floorlight_render::OrbitCamera;
use floorlight_ui::app::state::{AppState, house_bounds};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

#[test]
fn orbit_reports_shadow_frames_separately() {
    let house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let mut state = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    let waker = BenchWaker::new();
    let (server, client) = in_proc_pair(Arc::new(NoWake), waker.clone(), IN_PROC_CAPACITY);
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Snapshot { entities: vec![] })
        .unwrap();
    let report = run_bench(
        BenchScenario::Orbit,
        (320, 240),
        &house,
        &geo,
        &mut state,
        &client,
        &waker,
        Instant::now(),
        BenchTiming {
            orbit: Duration::from_millis(1500),
            quality: floorlight_render::Quality::Low,
            ..BenchTiming::default()
        },
    )
    .unwrap();
    let renders = report.shadow_renders.unwrap();
    eprintln!(
        "orbit: {} frames, p95 {:.2} ms; {renders} shadow renders, p95 {:?} ms",
        report.frames, report.frame_p95_ms, report.shadow_frame_p95_ms
    );
    // the first orbit frame and every 60th after it (slow adapters draw fewer than 60
    // frames in this short run, so the count follows the frames, not the clock)
    assert!(
        (1..=report.frames / 60 + 1).contains(&renders),
        "{renders} renders in {} frames",
        report.frames
    );
    assert!(report.shadow_frame_p95_ms.is_some());
    assert!(report.frames > renders);
    assert_eq!(
        report.quality.as_deref(),
        Some("low"),
        "P5.3.2: --quality reaches the run"
    );
}
