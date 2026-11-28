//! Platform-independent app logic: testable without winit or a GPU.

use std::collections::{HashMap, HashSet};

use floorlight_core::{ClientEnd, EntityKey, Replica, toggle_light};
use floorlight_house::ObjectId;
use floorlight_protocol::{AttrValue, EntityRef, EntityState, ServerMsg, attr};
use floorlight_render::{BlockInstance, OrbitCamera, PickSet};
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
    /// Object → its instance slot and bound entity.
    objects: HashMap<ObjectId, (u32, Option<EntityRef>)>,
    /// Entity → the instance slots that show it.
    slots_of: HashMap<EntityRef, Vec<u32>>,
    /// The instances as uploaded (emissive off), by slot.
    base: Vec<BlockInstance>,
    /// The entity behind each bound key seen so far, so a removed entity's instances can
    /// still be reset after the replica forgot its id.
    entity_of_key: HashMap<EntityKey, EntityRef>,
}

/// Warm white for lamps without a colour, linear RGB.
pub const WARM_WHITE: [f32; 3] = [1.0, 0.82, 0.48];

fn srgb_to_linear(c: f64) -> f32 {
    let c = (c / 255.0).clamp(0.0, 1.0);
    (if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }) as f32
}

/// The emissive tint of a light: `rgb_color` (or warm white) while on, scaled by
/// `brightness / 255`; transparent black otherwise.
pub fn light_emissive(state: &EntityState) -> [f32; 4] {
    if &*state.state != "on" {
        return [0.0; 4];
    }
    let rgb = match attr(&state.attributes, "rgb_color") {
        Some(AttrValue::List(c)) if c.len() == 3 => {
            let ch = |i: usize| match c[i] {
                AttrValue::Num(v) => srgb_to_linear(v),
                _ => 1.0,
            };
            [ch(0), ch(1), ch(2)]
        }
        _ => WARM_WHITE,
    };
    let a = match attr(&state.attributes, "brightness") {
        Some(AttrValue::Num(b)) => (*b / 255.0).clamp(0.0, 1.0) as f32,
        _ => 1.0,
    };
    [rgb[0], rgb[1], rgb[2], a]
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
            objects: HashMap::new(),
            slots_of: HashMap::new(),
            base: Vec::new(),
            entity_of_key: HashMap::new(),
        }
    }

    /// Takes the uploaded instances (slot = index, as `Renderer::set_house` assigns them),
    /// builds the pick set and binds every object's entity.
    pub fn set_scene(
        &mut self,
        house: &floorlight_house::House,
        instances: &[(ObjectId, BlockInstance)],
    ) {
        self.base = instances.iter().map(|(_, i)| *i).collect();
        self.objects.clear();
        self.slots_of.clear();
        let entity_of: HashMap<&ObjectId, EntityRef> = house
            .floors
            .iter()
            .flat_map(|f| f.objects.iter())
            .filter_map(|o| o.entity.as_ref().map(|e| (&o.id, e.to_ref())))
            .collect();
        for (slot, (id, _)) in instances.iter().enumerate() {
            let slot = slot as u32;
            let entity = entity_of.get(id).cloned();
            if let Some(e) = &entity {
                self.slots_of.entry(e.clone()).or_default().push(slot);
            }
            self.objects.insert(id.clone(), (slot, entity));
        }
        let picks: Vec<_> = instances
            .iter()
            .map(|(id, i)| (id.clone(), glam::Mat4::from_cols_array_2d(&i.model)))
            .collect();
        self.picks.set(&picks);
        self.bind_entities(self.slots_of.keys().cloned().collect::<Vec<_>>());
        // anything already known must show up in the first frame
        for e in self.slots_of.keys() {
            if let Some(k) = self.replica.key_of(e)
                && !self.dirty.contains(&k)
            {
                self.dirty.push(k);
            }
        }
    }

    /// The entity bound to the object under `px`, if any.
    pub fn entity_at(&self, px: Vec2, viewport: Vec2) -> Option<&EntityRef> {
        let ray = self.camera.ray(px, viewport);
        let (id, _) = self.picks.pick(&ray)?;
        self.objects.get(id)?.1.as_ref()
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
            let visible = match self.replica.id_of(key) {
                Some(id) if self.bound.contains(id) => {
                    // clones only the first time a key is seen
                    self.entity_of_key.entry(key).or_insert_with(|| id.clone());
                    true
                }
                Some(_) => false,
                // removed: visible if it was bound
                None => self.entity_of_key.contains_key(&key),
            };
            if visible && !self.dirty.contains(&key) {
                self.dirty.push(key);
            }
        }
        self.dirty.len() > before
    }

    /// Reverts timed-out commands and collects what became visible, without drawing.
    /// The shell calls it when a deadline is due, so an overdue deadline never lingers
    /// (and never spins the event loop) while no frame can be drawn. Returns `true` if a
    /// frame is needed.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        self.replica.tick(now_ms);
        self.collect_dirty();
        !self.dirty.is_empty()
    }

    /// Bound entities whose view changed since the last frame.
    pub fn dirty_bound(&self) -> &[EntityKey] {
        &self.dirty
    }

    /// Applies a camera gesture. Returns `true` when a redraw is needed.
    pub fn on_gesture(&mut self, g: Gesture, viewport: Vec2, end: &ClientEnd, now_ms: u64) -> bool {
        match g {
            Gesture::Orbit(d) => self.camera.orbit(d.x, d.y),
            Gesture::Pan(d) => self.camera.pan(d.x, d.y, viewport),
            Gesture::Zoom { factor, center } => self.camera.zoom(factor, center, viewport),
            Gesture::Release => self.camera.release(),
            Gesture::Tap(px) => return self.tap(px, viewport, end, now_ms),
            // room focus (P2.3.3) and the detail panel (P2.1.4) come later
            Gesture::DoubleTap(_) | Gesture::LongPress(_) => return false,
        }
        true
    }

    /// A tap toggles the on/off entity under it: the optimistic state is in the replica at
    /// once (so the next frame shows it), the command goes to the core. Returns `true` if
    /// something changed.
    fn tap(&mut self, px: Vec2, viewport: Vec2, end: &ClientEnd, now_ms: u64) -> bool {
        let Some(entity) = self.entity_at(px, viewport).cloned() else {
            return false;
        };
        let Some(cmd) = toggle_light(&self.replica, &entity) else {
            return false;
        };
        let msg = self.replica.command(cmd, now_ms);
        if let Err(e) = end.send(msg) {
            // the optimistic state reverts on the timeout
            tracing::warn!(error = %e, "command could not be queued");
        }
        // the optimistic patch changed the view, whether or not the key was dirty already
        self.collect_dirty();
        true
    }

    /// Advances time (command timeouts, camera inertia) and appends the instance updates
    /// for every bound entity whose view changed. Reuses `changes`; does not allocate in
    /// steady state.
    pub fn frame(
        &mut self,
        now_ms: u64,
        dt_ms: f32,
        changes: &mut Vec<(u32, BlockInstance)>,
    ) -> FrameNeeds {
        self.replica.tick(now_ms);
        self.collect_dirty();
        for &key in &self.dirty {
            let Some(id) = self.replica.id_of(key).or(self.entity_of_key.get(&key)) else {
                continue;
            };
            let Some(slots) = self.slots_of.get(id) else {
                continue;
            };
            let emissive = match self.replica.view_by_key(key) {
                Some(view) if id.domain() == "light" || id.domain() == "switch" => {
                    light_emissive(view)
                }
                // removed (or not a light): back to the uploaded look
                _ => [0.0; 4],
            };
            for &slot in slots {
                if let Some(base) = self.base.get(slot as usize) {
                    changes.push((slot, BlockInstance { emissive, ..*base }));
                }
            }
        }
        self.dirty.clear();
        changes.sort_unstable_by_key(|(slot, _)| *slot);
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
        app.frame(0, 16.0, &mut Vec::new());
        s.send(change("sensor.noise_0", "1")).unwrap();
        assert!(
            !app.on_server_msgs(&c, 1),
            "noise on an unbound entity: no frame"
        );
        s.send(change("light.demo", "on")).unwrap();
        assert!(app.on_server_msgs(&c, 2));
        assert_eq!(app.dirty_bound().len(), 1);
        app.frame(2, 16.0, &mut Vec::new());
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
        assert!(!app.frame(0, 16.0, &mut Vec::new()).keep_animating);
        app.on_gesture(Gesture::Orbit(Vec2::new(30.0, 0.0)), VP, &c, 0);
        app.frame(16, 16.0, &mut Vec::new());
        app.on_gesture(Gesture::Release, VP, &c, 16);
        let mut t = 32;
        while app.frame(t, 16.0, &mut Vec::new()).keep_animating {
            t += 16;
            assert!(t < 2_000, "inertia must settle");
        }
        assert!(!app.frame(t + 16, 16.0, &mut Vec::new()).keep_animating);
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
    fn emissive_follows_state_colour_and_brightness() {
        let on = |attrs: floorlight_protocol::Attributes| EntityState {
            state: "on".into(),
            attributes: attrs,
            last_changed: 0.0,
            last_updated: 0.0,
        };
        let mut off = on(vec![]);
        off.state = "off".into();
        assert_eq!(light_emissive(&off), [0.0; 4]);
        assert_eq!(light_emissive(&on(vec![])), [1.0, 0.82, 0.48, 1.0]);
        let red = on(vec![
            ("brightness".into(), AttrValue::Num(127.5)),
            (
                "rgb_color".into(),
                AttrValue::List(vec![
                    AttrValue::Num(255.0),
                    AttrValue::Num(0.0),
                    AttrValue::Num(0.0),
                ]),
            ),
        ]);
        assert_eq!(light_emissive(&red), [1.0, 0.0, 0.0, 0.5]);
    }

    fn minimal_scene() -> (AppState, ServerEnd, ClientEnd, floorlight_house::House) {
        let (mut app, s, c) = setup();
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let instances = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &instances);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("light.demo", "off")],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        assert_eq!(changes.len(), 1, "the lamp's initial state is uploaded");
        (app, s, c, house)
    }

    fn lamp_px(app: &AppState, house: &floorlight_house::House) -> Vec2 {
        let centre = crate::bench::first_lamp_centre(house).unwrap();
        crate::bench::project(app.camera.view_proj(VP), centre, VP).unwrap()
    }

    #[test]
    fn tap_on_lamp_sends_command_and_lights_the_next_frame() {
        let (mut app, s, c, house) = minimal_scene();
        let px = lamp_px(&app, &house);
        assert_eq!(
            app.entity_at(px, VP),
            Some(&EntityRef::new(SourceId(0), "light.demo"))
        );
        assert!(app.on_gesture(Gesture::Tap(px), VP, &c, 10));
        assert!(matches!(
            s.try_recv(),
            Some(floorlight_protocol::ClientMsg::Command { .. })
        ));
        let mut changes = Vec::new();
        app.frame(11, 16.0, &mut changes);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1.emissive, [1.0, 0.82, 0.48, 1.0]);
        let mut again = Vec::new();
        app.frame(12, 16.0, &mut again);
        assert!(again.is_empty(), "nothing changes without new input");
    }

    #[test]
    fn tap_redraws_even_if_the_lamp_is_already_dirty() {
        let (mut app, s, c, house) = minimal_scene();
        s.send(change("light.demo", "off")).unwrap();
        // a pending, not yet drawn change for the lamp
        s.send(change("light.demo", "on")).unwrap();
        app.on_server_msgs(&c, 5);
        assert!(!app.dirty_bound().is_empty());
        let px = lamp_px(&app, &house);
        assert!(app.on_gesture(Gesture::Tap(px), VP, &c, 10));
    }

    /// Review I1: a timed-out command is reverted by `tick` even when no frame is drawn
    /// (minimised window), so the deadline cannot stay overdue and spin the event loop.
    #[test]
    fn overdue_deadline_is_consumed_without_a_frame() {
        let (mut app, _s, c, house) = minimal_scene();
        let px = lamp_px(&app, &house);
        app.on_gesture(Gesture::Tap(px), VP, &c, 10);
        let deadline = app.replica.next_deadline_ms().unwrap();
        assert!(app.tick(deadline), "the revert is visible");
        assert_eq!(app.replica.next_deadline_ms(), None);
        assert_eq!(
            app.replica.next_deadline_ms(),
            None,
            "nothing left to wake for"
        );
        let mut changes = Vec::new();
        app.frame(deadline + 2, 16.0, &mut changes);
        assert_eq!(
            changes.len(),
            1,
            "the revert is still drawn in the next frame"
        );
        assert_eq!(changes[0].1.emissive, [0.0; 4]);
    }

    /// Review I3: a lamp whose entity disappears must not keep glowing.
    #[test]
    fn removed_entity_turns_its_lamp_off() {
        let (mut app, s, c, _) = minimal_scene();
        s.send(change("light.demo", "on")).unwrap();
        app.on_server_msgs(&c, 1);
        let mut changes = Vec::new();
        app.frame(1, 16.0, &mut changes);
        assert_eq!(changes[0].1.emissive[3], 1.0);
        s.send(ServerMsg::EntityDelta(vec![
            floorlight_protocol::EntityDiff::Remove {
                id: EntityRef::new(SourceId(0), "light.demo"),
            },
        ]))
        .unwrap();
        assert!(app.on_server_msgs(&c, 2));
        changes.clear();
        app.frame(2, 16.0, &mut changes);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1.emissive, [0.0; 4]);
    }

    #[test]
    fn tap_on_empty_floor_does_nothing() {
        let (mut app, s, c, _) = minimal_scene();
        assert!(!app.on_gesture(Gesture::Tap(Vec2::new(2.0, 2.0)), VP, &c, 10));
        assert!(s.try_recv().is_none());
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
