//! The vertical slice (P1.7.1): tap a lamp, see it lit in the very next frame, then
//! reconciled with Home Assistant. Mock HA + I/O thread + `AppState` + offscreen renderer
//! (lavapipe in CI, Metal on the Mac).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use floorlight_app::bench::{first_lamp_centre, project};
use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_house::{House, HouseGeometry, build_geometry, from_ron_str};
use floorlight_protocol::{ClientMsg, ConnectionState, EntityRef, PROTOCOL_VERSION, SourceId};
use floorlight_render::offscreen::render_offscreen;
use floorlight_render::{
    BlockInstance, GpuContext, GpuOptions, OFFSCREEN_FORMAT, OrbitCamera, Palette, Renderer,
    object_instances,
};
use floorlight_testkit::{Faults, MockEntity, MockHa, MockHaHandle, Scenario};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::{Gesture, GestureRecognizer, PointerButton, PointerEvent};
use glam::Vec2;

const SIZE: (u32, u32) = (400, 300);
const VP: Vec2 = Vec2::new(400.0, 300.0);

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

struct Slice {
    mock: MockHaHandle,
    _io: IoThread,
    client: ClientEnd,
    app: AppState,
    gpu: GpuContext,
    renderer: Renderer,
    house: House,
    changes: Vec<(u32, BlockInstance)>,
    start: Instant,
    /// Held for the whole test and declared last, so it is released only after the GPU
    /// context above is dropped: one device at a time. On lavapipe, creating and dropping
    /// devices in parallel test threads crashed this binary with SIGSEGV on CI (the same
    /// cause as `crates/render/tests/common/mod.rs`).
    _gpu_turn: MutexGuard<'static, ()>,
}

static GPU_TURN: Mutex<()> = Mutex::new(());

fn house() -> (House, HouseGeometry) {
    let h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let g = build_geometry(&h).unwrap();
    (h, g)
}

impl Slice {
    fn new(faults: Faults) -> Self {
        // a test that panicked while holding the turn does not block the others
        let gpu_turn = GPU_TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let mock = MockHa::start(Scenario {
            entities: vec![MockEntity::new("light.demo", "off")],
            faults,
            ..Scenario::default()
        });
        let wake = IoWake::new();
        let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
        let io = IoThread::spawn(
            IoConfig {
                ha_url: mock.url.clone(),
                token: Token::new(mock.token()),
                ca_file: None,
                refresh: None,
            },
            server,
            wake,
        )
        .unwrap();
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .unwrap();
        let (house, geo) = house();
        let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
        let mut renderer = Renderer::new(
            &gpu,
            OFFSCREEN_FORMAT,
            SIZE,
            Palette::blueprint_dark_placeholder(),
        );
        let objects = object_instances(&house, renderer.palette());
        renderer.set_house(&gpu, &geo, &objects);
        let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
        app.set_scene(&house, &objects);
        let mut s = Self {
            mock,
            _io: io,
            client,
            app,
            gpu,
            renderer,
            house,
            changes: Vec::new(),
            start: Instant::now(),
            _gpu_turn: gpu_turn,
        };
        s.pump_until(|app| {
            app.replica.connection() == ConnectionState::Connected
                && app.replica.view(&demo()).is_some()
        });
        s.frame();
        s
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// Drains server messages until `pred` holds (2 s at most).
    fn pump_until(&mut self, pred: impl Fn(&AppState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !pred(&self.app) {
            assert!(Instant::now() < deadline, "condition not reached in time");
            let now = self.now_ms();
            self.app.on_server_msgs(&self.client, now);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// One frame: tick, upload instance changes. Returns the number of changes.
    fn frame(&mut self) -> usize {
        self.changes.clear();
        let now = self.now_ms();
        self.app.frame(now, 16.0, &mut self.changes);
        self.renderer.update_instances(&self.gpu, &self.changes);
        self.changes.len()
    }

    fn lamp_px(&self) -> Vec2 {
        let c = first_lamp_centre(&self.house).unwrap();
        project(self.app.camera.view_proj(VP), c, VP).unwrap()
    }

    /// Mean colour of a 3 × 3 block around the lamp's projected centre.
    fn lamp_pixel(&mut self) -> [f32; 3] {
        let camera = self.app.camera.uniform(SIZE);
        let img = render_offscreen(&self.gpu, &mut self.renderer, &camera, SIZE);
        let p = self.lamp_px();
        let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
        let mut sum = [0.0; 3];
        for dy in -1..=1 {
            for dx in -1..=1 {
                let px = img.get_pixel((cx + dx) as u32, (cy + dy) as u32);
                for c in 0..3 {
                    sum[c] += f32::from(px[c]) / 9.0;
                }
            }
        }
        sum
    }

    fn tap(&mut self) {
        let px = self.lamp_px();
        let now = self.now_ms();
        assert!(
            self.app
                .on_gesture(Gesture::Tap(px), VP, &self.client, now)
                .redraw
        );
    }
}

fn demo() -> EntityRef {
    EntityRef::new(SourceId(0), "light.demo")
}

fn brightness(p: [f32; 3]) -> f32 {
    p[0] + p[1] + p[2]
}

fn is_warm(p: [f32; 3]) -> bool {
    p[0] > p[1] && p[1] > p[2]
}

#[test]
fn tap_shows_lamp_on_in_next_frame() {
    let mut s = Slice::new(Faults {
        delay_ms: 200,
        ..Faults::default()
    });
    let off = s.lamp_pixel();
    s.tap();
    assert_eq!(s.frame(), 1, "the very next frame updates the lamp");
    let on = s.lamp_pixel();
    assert!(is_warm(on), "lit lamp is warm white: {on:?}");
    assert!(brightness(on) > brightness(off) + 40.0, "{off:?} → {on:?}");
    // optimistic: HA has not confirmed yet
    assert!(s.app.replica.has_pending());
    assert_eq!(s.mock.state_of("light.demo").as_deref(), Some("off"));
}

#[test]
fn confirmation_does_not_flicker() {
    let mut s = Slice::new(Faults {
        delay_ms: 200,
        ..Faults::default()
    });
    s.tap();
    s.frame();
    let on = s.lamp_pixel();
    s.pump_until(|app| !app.replica.has_pending());
    assert_eq!(
        s.frame(),
        0,
        "a confirmation equal to the optimistic state changes nothing"
    );
    let after = s.lamp_pixel();
    for c in 0..3 {
        assert!((on[c] - after[c]).abs() <= 2.0, "{on:?} vs {after:?}");
    }
    assert_eq!(s.mock.state_of("light.demo").as_deref(), Some("on"));
}

#[test]
fn rejected_service_reverts_within_one_frame() {
    let mut s = Slice::new(Faults {
        reject_services: vec!["light".into()],
        ..Faults::default()
    });
    let off = s.lamp_pixel();
    s.tap();
    s.frame();
    assert!(brightness(s.lamp_pixel()) > brightness(off) + 40.0);
    // wait for the error result
    let deadline = Instant::now() + Duration::from_secs(2);
    while s.app.replica.has_pending() {
        assert!(Instant::now() < deadline);
        let now = s.now_ms();
        s.app.on_server_msgs(&s.client, now);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.frame(), 1, "the revert is drawn in the next frame");
    let back = s.lamp_pixel();
    for c in 0..3 {
        assert!((off[c] - back[c]).abs() <= 2.0, "{off:?} vs {back:?}");
    }
}

#[test]
fn drag_does_not_toggle() {
    let mut s = Slice::new(Faults::default());
    let px = s.lamp_px();
    let mut rec = GestureRecognizer::new();
    let mut out = Vec::new();
    rec.on_pointer(
        PointerEvent::Down {
            id: 0,
            pos: px,
            button: PointerButton::Primary,
        },
        0,
        &mut out,
    );
    rec.on_pointer(
        PointerEvent::Move {
            id: 0,
            pos: px + Vec2::new(20.0, 0.0),
        },
        50,
        &mut out,
    );
    rec.on_pointer(
        PointerEvent::Up {
            id: 0,
            pos: px + Vec2::new(20.0, 0.0),
        },
        100,
        &mut out,
    );
    for g in out.drain(..) {
        let now = s.now_ms();
        s.app.on_gesture(g, VP, &s.client, now);
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(s.mock.service_calls().is_empty());
    assert!(!s.app.replica.has_pending());
}
