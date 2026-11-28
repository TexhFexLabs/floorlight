//! Platform-independent app logic: testable without winit or a GPU.

use std::collections::HashSet;

use floorlight_core::{ClientEnd, EntityKey, Replica};
use floorlight_protocol::{EntityRef, ServerMsg};
use floorlight_render::{OrbitCamera, PickSet};
use floorlight_ui::Gesture;
use glam::Vec2;

/// What the next frame needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameNeeds {
    /// Request another frame right away (camera inertia, animations).
    pub keep_animating: bool,
}

pub struct AppState {
    pub replica: Replica,
    pub camera: OrbitCamera,
    pub picks: PickSet,
    /// Entities something in the house is bound to; only their changes need a frame.
    bound: HashSet<EntityRef>,
    /// Bound entities whose view changed since the last frame.
    dirty: Vec<EntityKey>,
    scratch: Vec<EntityKey>,
}

impl AppState {
    pub fn new(camera: OrbitCamera) -> Self {
        Self {
            replica: Replica::new(),
            camera,
            picks: PickSet::new(),
            bound: HashSet::new(),
            dirty: Vec::new(),
            scratch: Vec::new(),
        }
    }

    /// Declares the entities the house shows. Changes to any other entity never trigger a
    /// frame (SPEC §8.4 redraw policy; overlays and panels extend this in P4.1.2).
    pub fn bind_entities(&mut self, ids: impl IntoIterator<Item = EntityRef>) {
        self.bound = ids.into_iter().collect();
    }

    /// Every entity reference of every object in the house.
    pub fn bind_house(&mut self, house: &floorlight_house::House) {
        self.bind_entities(
            house
                .floors
                .iter()
                .flat_map(|f| f.objects.iter())
                .filter_map(|o| o.entity.as_ref().map(floorlight_house::Entity::to_ref)),
        );
    }

    /// Applies every queued server message. Returns `true` when something visible changed
    /// (a bound entity's view or the connection state), so a redraw is needed.
    pub fn on_server_msgs(&mut self, end: &ClientEnd, now_ms: u64) -> bool {
        let mut changed = false;
        while let Some(msg) = end.try_recv() {
            if let ServerMsg::ConnectionState(s) = &msg {
                changed |= *s != self.replica.connection();
            }
            self.replica.apply(&msg, now_ms);
        }
        changed | self.collect_dirty()
    }

    /// Moves the replica's dirty keys that are bound (or no longer resolvable, i.e.
    /// removed) into `self.dirty`. Returns `true` if any were.
    fn collect_dirty(&mut self) -> bool {
        self.scratch.clear();
        self.replica.drain_dirty(&mut self.scratch);
        let before = self.dirty.len();
        for &key in &self.scratch {
            let visible = self
                .replica
                .id_of(key)
                .is_none_or(|id| self.bound.contains(id));
            if visible && !self.dirty.contains(&key) {
                self.dirty.push(key);
            }
        }
        self.dirty.len() > before
    }

    /// Bound entities whose view changed since the last frame.
    pub fn dirty_bound(&self) -> &[EntityKey] {
        &self.dirty
    }

    /// Applies a camera gesture. Returns `true` when a redraw is needed.
    pub fn on_gesture(
        &mut self,
        g: Gesture,
        viewport: Vec2,
        _end: &ClientEnd,
        _now_ms: u64,
    ) -> bool {
        match g {
            Gesture::Orbit(d) => self.camera.orbit(d.x, d.y),
            Gesture::Pan(d) => self.camera.pan(d.x, d.y, viewport),
            Gesture::Zoom { factor, center } => self.camera.zoom(factor, center, viewport),
            Gesture::Release => self.camera.release(),
            // taps toggle entities in the vertical slice (P1.7.1)
            Gesture::Tap(_) | Gesture::DoubleTap(_) | Gesture::LongPress(_) => return false,
        }
        true
    }

    /// Advances time: command timeouts and camera inertia.
    pub fn frame(&mut self, now_ms: u64, dt_ms: f32) -> FrameNeeds {
        self.replica.tick(now_ms);
        self.collect_dirty();
        // the vertical slice (P1.7.1) turns these into instance updates
        self.dirty.clear();
        FrameNeeds {
            keep_animating: self.camera.update(dt_ms),
        }
    }
}

/// What to do with the surface after a resize or a surface error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAction {
    /// Minimised (0 × 0): leave the surface alone and do not draw until restored.
    Suspend,
    /// Same size: nothing to do.
    Keep,
    /// Reconfigure to the new size and draw once.
    Reconfigure((u32, u32)),
}

/// Review focus 5: a 0 × 0 size never touches the surface and never busy-loops.
pub fn surface_action(size: (u32, u32), last: (u32, u32)) -> SurfaceAction {
    if size.0 == 0 || size.1 == 0 {
        SurfaceAction::Suspend
    } else if size == last {
        SurfaceAction::Keep
    } else {
        SurfaceAction::Reconfigure(size)
    }
}

/// The result of acquiring the next surface texture, without the texture itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireStatus {
    Success,
    Suboptimal,
    Timeout,
    Occluded,
    Outdated,
    Lost,
    Validation,
}

/// What the shell does after acquiring a surface texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireAction {
    /// Draw and present.
    Draw,
    /// Draw and present, then reconfigure for the next frame.
    DrawThenReconfigure,
    /// Reconfigure the surface and request one more redraw.
    Reconfigure,
    /// Recreate the surface from the window, configure it and request one more redraw.
    Recreate,
    /// Skip this frame; a later event (resize, un-occlude, input) brings the next one.
    Skip,
}

/// At most this many redraws in a row are requested to recover the surface; then the
/// shell waits for the next event instead of busy-looping (review focus 5).
pub const MAX_SURFACE_RETRIES: u32 = 3;

/// Maps an acquire result to an action. `retries` counts recovery redraws in a row.
pub fn acquire_action(status: AcquireStatus, retries: u32) -> AcquireAction {
    let recover = |a| {
        if retries >= MAX_SURFACE_RETRIES {
            AcquireAction::Skip
        } else {
            a
        }
    };
    match status {
        AcquireStatus::Success => AcquireAction::Draw,
        AcquireStatus::Suboptimal => AcquireAction::DrawThenReconfigure,
        AcquireStatus::Outdated => recover(AcquireAction::Reconfigure),
        AcquireStatus::Lost => recover(AcquireAction::Recreate),
        AcquireStatus::Timeout | AcquireStatus::Occluded | AcquireStatus::Validation => {
            AcquireAction::Skip
        }
    }
}

/// The earliest of the optional deadlines (gesture long-press poll, command timeout):
/// the time the event loop must wake up without any input. `None` = sleep until an event.
pub fn next_wake_ms(deadlines: &[Option<u64>]) -> Option<u64> {
    deadlines.iter().flatten().copied().min()
}

/// The bounding box of all floors: every wall node from floor elevation to ceiling.
pub fn house_bounds(house: &floorlight_house::House) -> Option<floorlight_render::Aabb> {
    floorlight_render::Aabb::of_points(house.floors.iter().flat_map(|f| {
        f.nodes.values().flat_map(move |&(x, y)| {
            [
                glam::Vec3::new(x, y, f.elevation),
                glam::Vec3::new(x, y, f.elevation + f.height),
            ]
        })
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_core::{ServerEnd, Waker, in_proc_pair};
    use floorlight_protocol::{ConnectionState, EntityRef, EntityState, SourceId};
    use floorlight_render::Aabb;
    use glam::Vec3;

    use super::*;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    fn setup() -> (AppState, ServerEnd, ClientEnd) {
        let (s, c) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let cam = OrbitCamera::framing(Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(5.0, 4.0, 2.6),
        });
        (AppState::new(cam), s, c)
    }

    const VP: Vec2 = Vec2::new(800.0, 600.0);

    #[test]
    fn no_messages_no_redraw() {
        let (mut app, _s, c) = setup();
        assert!(!app.on_server_msgs(&c, 0));
    }

    #[test]
    fn state_messages_request_a_redraw() {
        let (mut app, s, c) = setup();
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        let st = EntityState {
            state: "on".into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        };
        s.send(ServerMsg::Snapshot {
            entities: vec![(EntityRef::new(SourceId(0), "light.demo"), st)],
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        assert_eq!(app.replica.connection(), ConnectionState::Connected);
        assert!(!app.on_server_msgs(&c, 1), "drained");
    }

    fn state(id: &str, s: &str) -> (EntityRef, EntityState) {
        (
            EntityRef::new(SourceId(0), id),
            EntityState {
                state: s.into(),
                attributes: vec![],
                last_changed: 0.0,
                last_updated: 0.0,
            },
        )
    }

    fn change(id: &str, s: &str) -> ServerMsg {
        ServerMsg::EntityDelta(vec![floorlight_protocol::EntityDiff::Change {
            id: EntityRef::new(SourceId(0), id),
            state: Some(s.into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: None,
            last_updated: None,
        }])
    }

    #[test]
    fn only_bound_entities_request_a_redraw() {
        let (mut app, s, c) = setup();
        app.bind_entities([EntityRef::new(SourceId(0), "light.demo")]);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("light.demo", "off"), state("sensor.noise_0", "0")],
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        app.frame(0, 16.0);
        s.send(change("sensor.noise_0", "1")).unwrap();
        assert!(
            !app.on_server_msgs(&c, 1),
            "noise on an unbound entity: no frame"
        );
        s.send(change("light.demo", "on")).unwrap();
        assert!(app.on_server_msgs(&c, 2));
        assert_eq!(app.dirty_bound().len(), 1);
        app.frame(2, 16.0);
        assert!(app.dirty_bound().is_empty());
    }

    #[test]
    fn repeated_connection_state_does_not_redraw() {
        let (mut app, s, c) = setup();
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        assert!(!app.on_server_msgs(&c, 1));
    }

    #[test]
    fn idle_frame_does_not_request_more() {
        let (mut app, _s, c) = setup();
        assert!(!app.frame(0, 16.0).keep_animating);
        app.on_gesture(Gesture::Orbit(Vec2::new(30.0, 0.0)), VP, &c, 0);
        app.frame(16, 16.0);
        app.on_gesture(Gesture::Release, VP, &c, 16);
        let mut t = 32;
        while app.frame(t, 16.0).keep_animating {
            t += 16;
            assert!(t < 2_000, "inertia must settle");
        }
        assert!(!app.frame(t + 16, 16.0).keep_animating);
    }

    #[test]
    fn camera_gestures_redraw_and_taps_do_not_yet() {
        let (mut app, _s, c) = setup();
        assert!(app.on_gesture(
            Gesture::Zoom {
                factor: 1.2,
                center: VP * 0.5
            },
            VP,
            &c,
            0
        ));
        assert!(app.on_gesture(Gesture::Pan(Vec2::new(5.0, 0.0)), VP, &c, 0));
        assert!(!app.on_gesture(Gesture::Tap(VP * 0.5), VP, &c, 0));
    }

    #[test]
    fn surface_errors_recover_without_busy_loop() {
        use AcquireAction as A;
        use AcquireStatus as S;
        assert_eq!(acquire_action(S::Success, 0), A::Draw);
        assert_eq!(acquire_action(S::Suboptimal, 0), A::DrawThenReconfigure);
        assert_eq!(acquire_action(S::Outdated, 0), A::Reconfigure);
        assert_eq!(acquire_action(S::Lost, 0), A::Recreate);
        assert_eq!(acquire_action(S::Timeout, 0), A::Skip);
        assert_eq!(acquire_action(S::Occluded, 0), A::Skip);
        assert_eq!(acquire_action(S::Validation, 0), A::Skip);
        assert_eq!(
            acquire_action(S::Outdated, MAX_SURFACE_RETRIES),
            A::Skip,
            "give up after a few retries instead of spinning"
        );
        assert_eq!(acquire_action(S::Lost, MAX_SURFACE_RETRIES), A::Skip);
    }

    #[test]
    fn next_wake_is_the_earliest_deadline() {
        assert_eq!(next_wake_ms(&[None, None]), None);
        assert_eq!(next_wake_ms(&[Some(500), None, Some(120)]), Some(120));
    }

    #[test]
    fn bounds_cover_all_floors() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let b = house_bounds(&house).unwrap();
        assert_eq!(b.min, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(b.max, Vec3::new(5.0, 4.0, 2.6));
    }

    #[test]
    fn zero_size_resize_is_noop() {
        assert_eq!(surface_action((0, 0), (800, 600)), SurfaceAction::Suspend);
        assert_eq!(surface_action((800, 0), (800, 600)), SurfaceAction::Suspend);
        assert_eq!(surface_action((800, 600), (800, 600)), SurfaceAction::Keep);
        assert_eq!(
            surface_action((1024, 768), (800, 600)),
            SurfaceAction::Reconfigure((1024, 768))
        );
        assert_eq!(
            surface_action((800, 600), (0, 0)),
            SurfaceAction::Reconfigure((800, 600)),
            "restore after minimise"
        );
    }
}
