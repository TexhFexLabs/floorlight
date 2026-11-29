//! Tap, long press, right click and confirmation (P2.1.4): synthetic pointer events
//! replayed through the gesture recognizer into `AppState`.

use std::sync::Arc;

use floorlight_app::bench::{first_lamp_centre, project};
use floorlight_core::{ClientEnd, Replica, ServerEnd, VisualState, Waker, in_proc_pair, toggle};
use floorlight_house::{House, ObjectId, ObjectKind, from_ron_str};
use floorlight_protocol::{
    ClientMsg, Command, ConnectionState, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_render::{OrbitCamera, Palette, object_instances};
use floorlight_ui::app::state::{AppState, GestureOutcome, house_bounds};
use floorlight_ui::devices::PanelCtx;
use floorlight_ui::{DeviceKind, GestureRecognizer, PointerButton, PointerEvent};
use glam::Vec2;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

const VP: Vec2 = Vec2::new(800.0, 600.0);

/// A test-only kind that asks before it toggles (like a lock in phase 7+).
struct Careful;

impl DeviceKind for Careful {
    fn id(&self) -> &'static str {
        "careful"
    }
    fn matches(&self, _: &str, _: &EntityState, _: &ObjectKind) -> bool {
        false
    }
    fn visual(&self, _: &EntityState) -> VisualState {
        VisualState::default()
    }
    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }
    fn requires_confirmation(&self, _: &EntityState) -> bool {
        true
    }
    fn panel(&self, _: &mut egui::Ui, _: &mut PanelCtx<'_>) -> Vec<Command> {
        Vec::new()
    }
}

struct Rig {
    app: AppState,
    server: ServerEnd,
    client: ClientEnd,
    gestures: GestureRecognizer,
    lamp: Vec2,
}

fn rig(device: Option<&str>) -> Rig {
    let mut house: House =
        from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    house.floors[0].objects[0].device = device.map(Into::into);
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 64);
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    app.registry.register(Box::new(Careful));
    let objects = object_instances(&house, &Palette::blueprint_dark_placeholder());
    app.set_scene(&house, &objects);
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![(
                EntityRef::new(SourceId(0), "light.demo"),
                EntityState {
                    state: "off".into(),
                    attributes: vec![],
                    last_changed: 0.0,
                    last_updated: 0.0,
                },
            )],
        })
        .unwrap();
    app.on_server_msgs(&client, 0);
    let lamp = project(
        app.camera.view_proj(VP),
        first_lamp_centre(&house).unwrap(),
        VP,
    )
    .unwrap();
    Rig {
        app,
        server,
        client,
        gestures: GestureRecognizer::new(),
        lamp,
    }
}

impl Rig {
    /// Replays `events` (with their times) and polls the recognizer at `poll_at`; returns
    /// the combined outcome.
    fn replay(&mut self, events: &[(PointerEvent, u64)], poll_at: &[u64]) -> GestureOutcome {
        let mut out = Vec::new();
        let mut total = GestureOutcome::default();
        let mut feed = |rig: &mut Rig, out: &mut Vec<_>, now| {
            for g in out.drain(..) {
                total.merge(rig.app.on_gesture(g, VP, &rig.client, now));
            }
        };
        let mut polls = poll_at.iter().peekable();
        for &(ev, t) in events {
            while let Some(&&p) = polls.peek()
                && p <= t
            {
                self.gestures.poll(p, &mut out);
                feed(self, &mut out, p);
                polls.next();
            }
            self.gestures.on_pointer(ev, t, &mut out);
            feed(self, &mut out, t);
        }
        total
    }

    fn commands(&self) -> usize {
        std::iter::from_fn(|| self.server.try_recv())
            .filter(|m| matches!(m, ClientMsg::Command { .. }))
            .count()
    }
}

fn down(p: Vec2, button: PointerButton) -> PointerEvent {
    PointerEvent::Down {
        id: 1,
        pos: p,
        button,
    }
}

fn mv(p: Vec2) -> PointerEvent {
    PointerEvent::Move { id: 1, pos: p }
}

fn up(p: Vec2) -> PointerEvent {
    PointerEvent::Up { id: 1, pos: p }
}

#[test]
fn tap_on_lamp_toggles_once() {
    let mut r = rig(None);
    let p = r.lamp;
    let out = r.replay(&[(down(p, PointerButton::Primary), 0), (up(p), 80)], &[]);
    assert!(out.redraw);
    assert_eq!(r.commands(), 1);
}

#[test]
fn long_press_opens_panel_and_does_not_toggle() {
    let mut r = rig(None);
    let p = r.lamp;
    let out = r.replay(&[(down(p, PointerButton::Touch), 0), (up(p), 600)], &[450]);
    assert_eq!(out.open_panel, Some(ObjectId::from("lamp1")));
    assert_eq!(r.commands(), 0);
}

#[test]
fn right_click_opens_panel() {
    let mut r = rig(None);
    let p = r.lamp;
    let out = r.replay(&[(down(p, PointerButton::Secondary), 0), (up(p), 60)], &[]);
    assert_eq!(out.open_panel, Some(ObjectId::from("lamp1")));
    assert_eq!(r.commands(), 0);
}

#[test]
fn drag_never_toggles() {
    let mut r = rig(None);
    let p = r.lamp;
    let out = r.replay(
        &[
            (down(p, PointerButton::Primary), 0),
            (mv(p + Vec2::new(9.0, 0.0)), 20),
            (mv(p), 40),
            (up(p), 60),
        ],
        &[],
    );
    assert_eq!(out.open_panel, None);
    assert_eq!(r.commands(), 0, "the slop is sticky");
}

#[test]
fn panel_on_empty_space_opens_nothing() {
    let mut r = rig(None);
    let p = Vec2::new(2.0, 2.0);
    let out = r.replay(&[(down(p, PointerButton::Secondary), 0), (up(p), 60)], &[]);
    assert_eq!(out.open_panel, None);
}

#[test]
fn confirmation_hook_defers_the_command() {
    let mut r = rig(Some("careful"));
    let p = r.lamp;
    let out = r.replay(&[(down(p, PointerButton::Primary), 0), (up(p), 80)], &[]);
    assert_eq!(out.confirm, Some(ObjectId::from("lamp1")));
    assert_eq!(r.commands(), 0, "nothing goes out before the user confirms");
    assert!(r.app.confirm_tap(&ObjectId::from("lamp1"), &r.client, 100));
    assert_eq!(r.commands(), 1);
}
