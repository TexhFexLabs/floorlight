//! Disconnect user experience against the mock Home Assistant (P2.1.6): a banner,
//! blocked taps, nothing sent while disconnected, and a full restore after the reconnect.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::bench::{first_lamp_centre, project};
use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_house::from_ron_str;
use floorlight_protocol::{ClientMsg, EntityRef, PROTOCOL_VERSION, SourceId};
use floorlight_render::{OrbitCamera, Palette, object_instances};
use floorlight_testkit::{MockEntity, MockHa, MockHaHandle, Scenario};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::{Gesture, I18n, banner_text};
use glam::Vec2;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

const VP: Vec2 = Vec2::new(800.0, 600.0);
const T: Duration = Duration::from_secs(5);

struct Rig {
    mock: MockHaHandle,
    _io: IoThread,
    client: ClientEnd,
    app: AppState,
    lamp: Vec2,
    start: Instant,
}

impl Rig {
    fn new() -> Self {
        let mock = MockHa::start(Scenario {
            entities: vec![MockEntity::new("light.demo", "off")],
            ..Scenario::default()
        });
        let wake = IoWake::new();
        let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
        let io = IoThread::spawn(
            IoConfig {
                ha_url: mock.url.clone(),
                token: Token::new("mock-token"),
                ca_file: None,
                refresh: None,
            },
            server,
            wake,
        )
        .expect("io thread");
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .unwrap();
        let house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
        let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
        app.set_scene(
            &house,
            &object_instances(&house, &Palette::blueprint_dark_placeholder()),
        );
        let lamp = project(
            app.camera.view_proj(VP),
            first_lamp_centre(&house).unwrap(),
            VP,
        )
        .unwrap();
        Self {
            mock,
            _io: io,
            client,
            app,
            lamp,
            start: Instant::now(),
        }
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// Feeds server messages into the app until `pred` holds.
    fn pump_until(&mut self, mut pred: impl FnMut(&AppState) -> bool) -> bool {
        let deadline = Instant::now() + T;
        while Instant::now() < deadline {
            let now = self.now();
            self.app.on_server_msgs(&self.client, now);
            if pred(&self.app) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn connected_with_lamp(&mut self) -> bool {
        let demo = EntityRef::new(SourceId(0), "light.demo");
        self.pump_until(|a| a.controls_enabled() && a.replica.view(&demo).is_some())
    }

    fn tap(&mut self) -> floorlight_ui::app::state::GestureOutcome {
        let now = self.now();
        let lamp = self.lamp;
        self.app
            .on_gesture(Gesture::Tap(lamp), VP, &self.client, now)
    }
}

#[test]
fn banner_and_blocked_taps() {
    let mut r = Rig::new();
    assert!(r.connected_with_lamp());
    let i18n = I18n::new("en");
    assert_eq!(banner_text(&i18n, r.app.replica.connection()), None);

    r.mock.kick_clients();
    assert!(
        r.pump_until(|a| !a.controls_enabled()),
        "the drop is noticed"
    );
    assert!(banner_text(&i18n, r.app.replica.connection()).is_some());
    let out = r.tap();
    assert!(out.blocked, "the tap says why nothing happens");
    std::thread::sleep(Duration::from_millis(200));
    assert!(r.mock.service_calls().is_empty(), "nothing was sent");
}

#[test]
fn reconnect_restores_without_a_restart() {
    let mut r = Rig::new();
    assert!(r.connected_with_lamp());
    r.mock.kick_clients();
    assert!(r.pump_until(|a| !a.controls_enabled()));
    assert!(r.tap().blocked);
    // the I/O thread reconnects by itself (backoff 1 s)
    assert!(r.connected_with_lamp(), "reconnected and resynced");
    assert!(r.tap().redraw);
    let deadline = Instant::now() + T;
    while r.mock.service_calls().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        r.mock.service_calls().len(),
        1,
        "exactly the one tap after the reconnect"
    );
}
