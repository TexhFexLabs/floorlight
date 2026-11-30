//! The `ui-anim` bench (P8.2.1, D24): a static 3D scene is rendered once, then every UI
//! frame (pointer sweep + detail panel toggle) blits the scene cache and paints egui.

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
fn ui_anim_renders_scene_once() {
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
        BenchScenario::UiAnim,
        (640, 480),
        &house,
        &geo,
        &mut state,
        &client,
        &waker,
        Instant::now(),
        BenchTiming {
            orbit: Duration::from_millis(600),
            quality: floorlight_render::Quality::Medium,
            ..BenchTiming::default()
        },
    )
    .unwrap();
    eprintln!(
        "ui-anim: {} frames, p50 {:.2} ms, p95 {:.2} ms, scene_renders={:?}",
        report.frames, report.frame_p50_ms, report.frame_p95_ms, report.scene_renders
    );
    assert_eq!(report.scenario, "ui-anim");
    assert_eq!(report.scene_renders, Some(1));
    assert!(report.frames > 2);
}
