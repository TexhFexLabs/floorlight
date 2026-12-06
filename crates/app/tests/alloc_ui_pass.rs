//! Heap blocks per UI pass on the main pages with the demo house and the demo entities
//! (quality P10.Q.2: the before/after measure of UI allocation fixes such as Q-UIX-1).
//!
//! egui may allocate (CLAUDE.md), so this is a measurement, not a zero check: run it with
//! `cargo test -p floorlight-app --test alloc_ui_pass -- --ignored --nocapture` and
//! compare the printed numbers. The only assertion is a loose upper bound, so a large
//! regression shows in CI's ignored-test runs.

use std::sync::Arc;

use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_protocol::{ConnectionState, EntityDiff, ServerMsg};
use floorlight_render::OrbitCamera;
use floorlight_ui::I18n;
use floorlight_ui::app::host::Host;
use floorlight_ui::app::page::Page;
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::app::{Scene, Shell, UiState};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

struct Host1 {
    time: f64,
}

impl Host for Host1 {
    fn request_redraw(&mut self) {}
    fn pick_import(&mut self) {}
    fn egui_input(&mut self) -> egui::RawInput {
        self.time += 1.0 / 60.0;
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            time: Some(self.time),
            ..Default::default()
        }
    }
    fn egui_output(&mut self, _: egui::PlatformOutput) {}
    fn save_conflict(&mut self, _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn unix_ms(&self) -> u64 {
        1_800_000_000_000 + (self.time * 1000.0) as u64
    }
}

const WARMUP: u64 = 30;
const FRAMES: u64 = 100;

#[test]
#[ignore = "a measurement; run with --ignored --nocapture"]
fn heap_blocks_per_ui_pass() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let house = from_ron_str(include_str!("../assets/demo.house.ron")).expect("demo house");
    let geometry = build_geometry(&house).expect("geometry");
    let demo = floorlight_sources::demo::DemoSource::new(7, 1_800_000_000.0);
    let entities = demo
        .snapshot()
        .into_iter()
        .filter_map(|d| match d {
            EntityDiff::Add { id, state } => Some((id, state)),
            _ => None,
        })
        .collect();
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    let app = AppState::new(OrbitCamera::framing(house_bounds(&house).expect("bounds")));
    let mut shell = Shell::new(
        app,
        client,
        Scene {
            house,
            geometry,
            rev: 1,
        },
        UiState::new(I18n::new("en")),
    );
    shell.set_window((1440, 900), 1.0);
    let mut host = Host1 { time: 0.0 };
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .expect("send");
    server.send(ServerMsg::Snapshot { entities }).expect("send");
    shell.wake(0, &mut host);

    let mut now = 0;
    for (name, page) in [
        ("3D", Page::Scene3d),
        ("List", Page::List),
        ("Dashboard", Page::Dashboard),
    ] {
        shell.set_page(page, &mut host);
        for _ in 0..WARMUP {
            now += 16;
            let _ = shell.ui_pass_for_test(now, &mut host);
        }
        let before = dhat::HeapStats::get().total_blocks;
        for _ in 0..FRAMES {
            now += 16;
            let _ = shell.ui_pass_for_test(now, &mut host);
        }
        let per_frame = (dhat::HeapStats::get().total_blocks - before) / FRAMES;
        println!("{name}: {per_frame} heap blocks per UI pass");
        assert!(per_frame < 100_000, "{name}: {per_frame}");
    }
}
