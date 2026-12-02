//! The `idle-live` bench in a shortened run (P4.1.2): noise on 200 unbound sensors and one
//! live sensor on the visible climate badge of the bench house.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::args::BenchScenario;
use floorlight_app::bench::{BenchTiming, BenchWaker, run_bench};
use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_protocol::{
    ConnectionState, EntityDiff, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_render::OrbitCamera;
use floorlight_ui::app::state::{AppState, house_bounds};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn st(s: &str) -> EntityState {
    EntityState {
        state: s.into(),
        attributes: vec![],
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn change(id: &str, s: String) -> ServerMsg {
    ServerMsg::EntityDelta(vec![EntityDiff::Change {
        id: EntityRef::new(SourceId(0), id),
        state: Some(s.into()),
        set_attrs: vec![],
        remove_attrs: vec![],
        last_changed: None,
        last_updated: None,
    }])
}

#[test]
fn idle_live_draws_at_most_one_frame_per_second() {
    let house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let mut state = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    let waker = BenchWaker::new();
    let (server, client) = in_proc_pair(Arc::new(NoWake), waker.clone(), IN_PROC_CAPACITY);
    let live = "sensor.bench_live_temp";
    let mut entities: Vec<_> = (0..200)
        .map(|i| {
            (
                EntityRef::new(SourceId(0), &format!("sensor.bench_noise_{i}")),
                st("0"),
            )
        })
        .collect();
    entities.push((EntityRef::new(SourceId(0), live), st("21.0")));
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server.send(ServerMsg::Snapshot { entities }).unwrap();
    let window = Duration::from_secs(5);
    let start = Instant::now();
    let report = std::thread::scope(|scope| {
        scope.spawn(move || {
            // 50 changes/s of noise and 1/s on the live sensor, past the settle time
            let t0 = Instant::now();
            let mut n = 0u64;
            while t0.elapsed() < window + Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(20));
                n += 1;
                let _ = server.send(change(
                    &format!("sensor.bench_noise_{}", n % 200),
                    n.to_string(),
                ));
                if n.is_multiple_of(50) {
                    let _ = server.send(change(live, format!("21.{}", n / 50 % 10)));
                }
            }
        });
        run_bench(
            BenchScenario::IdleLive,
            (800, 600),
            &house,
            &geo,
            &mut state,
            &client,
            &waker,
            start,
            BenchTiming {
                idle: window,
                ..BenchTiming::default()
            },
        )
        .unwrap()
    });
    let frames = report.idle_frames.unwrap();
    eprintln!(
        "idle-live: {frames} frames, {:?} frames/s, CPU {:?} %",
        report.frames_per_s, report.cpu_percent
    );
    // the live sensor refreshes at most once a second (4 frames here, 6 seen on loaded CI
    // runners): the test catches a broken throttle (one frame per change = 250+), not
    // timing noise. The budget itself (`budgets.toml`, 1 frame/s) is checked by the bench
    // on real hardware (owner, 2026-12-02).
    assert!(frames <= 7, "{frames} frames in 5 s");
    // the live sensor's badge is visible: its changes do draw
    assert!(
        frames >= 2,
        "the visible badge refreshed only {frames} times"
    );
    assert!(
        report.frames_per_s.unwrap() <= 1.4,
        "{:?}",
        report.frames_per_s
    );
}
