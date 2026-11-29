//! The redraw policy under live traffic (P4.1.2, SPEC §8.4).

use std::sync::Arc;

use floorlight_core::{ClientEnd, ServerEnd, Waker, in_proc_pair};
use floorlight_house::{House, OverlayVisibility, from_ron_str};
use floorlight_protocol::{
    ConnectionState, EntityDiff, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_render::{OrbitCamera, Palette, object_instances};
use floorlight_ui::app::redraw::{Class, Redraw, RedrawPolicy, Vis};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::overlay::*;
use glam::{Vec2, Vec3};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn st(s: &str) -> EntityState {
    EntityState {
        state: s.into(),
        attributes: vec![],
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn change(id: &str, s: &str) -> ServerMsg {
    ServerMsg::EntityDelta(vec![EntityDiff::Change {
        id: r(id),
        state: Some(s.into()),
        set_attrs: vec![],
        remove_attrs: vec![],
        last_changed: None,
        last_updated: None,
    }])
}

fn bench() -> House {
    from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap()
}

/// The bench house bound to the state, connected, with every entity in `extra` known.
fn setup(house: &House, extra: &[(&str, &str)]) -> (AppState, ServerEnd, ClientEnd) {
    let (s, c) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 1024);
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(house).unwrap()));
    let objects = object_instances(house, &Palette::blueprint_dark_placeholder());
    app.set_scene(house, &objects);
    app.set_floors(house);
    s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    let mut entities: Vec<_> = house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter_map(|o| o.entity.as_ref())
        .map(|e| (e.to_ref(), st("off")))
        .collect();
    entities.extend(extra.iter().map(|(id, s)| (r(id), st(s))));
    s.send(ServerMsg::Snapshot { entities }).unwrap();
    app.on_server_msgs(&c, 0);
    app.frame(0, 16.0, &mut Vec::new());
    (app, s, c)
}

#[test]
fn unbound_noise_never_redraws() {
    let house = bench();
    let noise: Vec<(String, String)> = (0..20)
        .map(|i| (format!("sensor.noise_{i}"), "0".to_owned()))
        .collect();
    let extra: Vec<(&str, &str)> = noise
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (mut app, s, c) = setup(&house, &extra);
    for i in 0..500u64 {
        s.send(change(&format!("sensor.noise_{}", i % 20), &i.to_string()))
            .unwrap();
        assert!(!app.on_server_msgs(&c, 10 + i), "change {i}");
    }
    assert_eq!(app.next_wake_ms(), None);
}

#[test]
fn numeric_badge_refreshes_once_per_second() {
    let mut p = RedrawPolicy::new();
    let id = r("sensor.temp");
    p.bind(&id, Vis::OVERLAY, Class::Numeric);
    p.set_visible(&id, Vis::OVERLAY, true);
    // the first value after binding: a frame at once
    assert_eq!(p.on_change(&id, Some(&st("21.0")), 0), Redraw::Now);
    p.frame_drawn(0);
    assert_eq!(p.on_change(&id, Some(&st("21.1")), 100), Redraw::At(1_000));
    assert_eq!(p.on_change(&id, Some(&st("21.2")), 900), Redraw::At(1_000));
    assert_eq!(p.next_due_ms(), Some(1_000));
    assert!(!p.take_due(999));
    assert!(p.take_due(1_000));
    p.frame_drawn(1_000);
    assert_eq!(
        p.on_change(&id, Some(&st("21.3")), 1_500),
        Redraw::At(2_000)
    );
    assert!(p.take_due(2_000));
    p.frame_drawn(2_000);
    assert_eq!(p.next_due_ms(), None);
}

#[test]
fn flips_are_never_throttled() {
    let mut p = RedrawPolicy::new();
    let temp = r("sensor.temp");
    let lamp = r("light.a");
    p.bind(&temp, Vis::OVERLAY, Class::Numeric);
    p.bind(&lamp, Vis::SCENE, Class::Discrete);
    p.set_visible(&temp, Vis::OVERLAY, true);
    p.set_visible(&lamp, Vis::SCENE, true);
    p.on_change(&temp, Some(&st("21.5")), 0);
    p.on_change(&lamp, Some(&st("on")), 0);
    p.frame_drawn(0);
    assert_eq!(
        p.on_change(&temp, Some(&st("unavailable")), 200),
        Redraw::Now
    );
    assert_eq!(p.on_change(&temp, Some(&st("21.5")), 300), Redraw::Now);
    assert_eq!(p.on_change(&lamp, Some(&st("off")), 200), Redraw::Now);
}

#[test]
fn coalesced_into_one_frame() {
    let house = bench();
    let (mut app, s, c) = setup(&house, &[]);
    let lights: Vec<String> = house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter_map(|o| o.entity.as_ref())
        .map(|e| e.0.to_string())
        .filter(|e| e.starts_with("light."))
        .take(30)
        .collect();
    assert_eq!(lights.len(), 30);
    for l in &lights {
        s.send(change(l, "on")).unwrap();
    }
    // all 30 arrive before the shell's next wake: one request
    assert!(app.on_server_msgs(&c, 100));
    assert_eq!(app.dirty_bound().len(), 30);
    let mut changes = Vec::new();
    app.frame(116, 16.0, &mut changes);
    assert!(!changes.is_empty());
    assert!(app.dirty_bound().is_empty(), "one frame applied all 30");
    assert!(!app.on_server_msgs(&c, 120), "nothing left");
}

#[test]
fn hidden_changes_apply_at_the_next_frame() {
    let house = bench();
    let upper = house.floors[1]
        .objects
        .iter()
        .filter_map(|o| o.entity.as_ref())
        .find(|e| e.0.starts_with("light."))
        .expect("a lamp upstairs")
        .0
        .to_string();
    let (mut app, s, c) = setup(&house, &[]);
    app.set_active_floor(Some(0));
    app.frame(10, 16.0, &mut Vec::new());
    s.send(change(&upper, "on")).unwrap();
    assert!(
        !app.on_server_msgs(&c, 20),
        "a lamp on a hidden floor needs no frame"
    );
    assert_eq!(app.next_wake_ms(), None);
    // switching floors draws a frame: it carries the lamp's new look
    app.set_active_floor(Some(1));
    let mut changes = Vec::new();
    app.frame(30, 16.0, &mut changes);
    let lit = changes
        .iter()
        .any(|(_, i)| i.emissive[3] > 0.0 || i.emissive[..3].iter().any(|c| *c > 0.0));
    assert!(lit, "the upstairs lamp shows its new state: {changes:?}");
}

struct MediaCard {
    anchor: Vec3,
    entities: Vec<EntityRef>,
}

impl OverlayWidget for MediaCard {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        50
    }
    fn importance(&self, _: &floorlight_core::Replica) -> Importance {
        Importance::Normal
    }
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(220.0, 72.0)
    }
    fn ui(&self, _: &mut egui::Ui, _: &mut OverlayCtx<'_>) {}
    fn floor(&self) -> usize {
        0
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }
    fn visibility(&self) -> OverlayVisibility {
        OverlayVisibility::WhenActive
    }
    fn active(&self, replica: &floorlight_core::Replica) -> bool {
        replica
            .view(&self.entities[0])
            .is_some_and(|s| matches!(&*s.state, "playing" | "paused"))
    }
}

#[test]
fn when_active_overlay_appears_on_the_flip() {
    let house = bench();
    let (mut app, s, c) = setup(&house, &[("media_player.x", "idle")]);
    let f = &house.floors[0];
    let o = &f.objects[0];
    let card = MediaCard {
        anchor: Vec3::new(o.pos.0, o.pos.1, f.elevation + 1.0),
        entities: vec![r("media_player.x")],
    };
    let mut set = OverlaySet::with_widgets(&house, vec![Box::new(card)]);
    app.bind_overlays(&set);
    let viewport = Vec2::new(800.0, 600.0);
    fn view(app: &AppState) -> OverlayView<'_> {
        OverlayView {
            replica: &app.replica,
            density: MarkerDensity::All,
            active_floor: None,
            exploded: false,
            // the framing camera is far from the bench house
            max_dist: 1_000.0,
            label_dist: 12.0,
        }
    }
    let camera = app.camera.clone();
    assert!(set.update(&camera, viewport, view(&app)).is_empty(), "idle");
    app.overlays_shown(&set);
    s.send(change("media_player.x", "playing")).unwrap();
    assert!(app.on_server_msgs(&c, 100), "the flip requests a frame");
    app.frame(116, 16.0, &mut Vec::new());
    assert_eq!(set.update(&camera, viewport, view(&app)).len(), 1);
    app.overlays_shown(&set);
    s.send(change("media_player.x", "idle")).unwrap();
    assert!(app.on_server_msgs(&c, 200), "and the inverse flip");
    app.frame(216, 16.0, &mut Vec::new());
    assert!(set.update(&camera, viewport, view(&app)).is_empty());
}

#[test]
fn dashboard_cadence_is_five_seconds() {
    let mut p = RedrawPolicy::new();
    let id = r("sensor.cpu");
    p.bind(&id, Vis::DASHBOARD, Class::Numeric);
    p.set_visible(&id, Vis::DASHBOARD, true);
    p.on_change(&id, Some(&st("10")), 0);
    p.frame_drawn(0);
    assert_eq!(p.on_change(&id, Some(&st("11")), 100), Redraw::At(5_000));
    // visible on an overlay too: the faster cadence
    p.bind(&id, Vis::OVERLAY, Class::Numeric);
    p.set_visible(&id, Vis::OVERLAY, true);
    assert_eq!(p.on_change(&id, Some(&st("12")), 200), Redraw::At(1_000));
}

/// Review I2: the shell syncs the dashboard page on every frame and wake. While the page
/// is open the scene is hidden, also after a floor switch; closing it brings the scene
/// back.
#[test]
fn dashboard_page_hides_the_scene_until_closed() {
    let house = bench();
    let (mut app, s, c) = setup(&house, &[]);
    s.send(change("light.bench_0", "on")).unwrap();
    assert!(app.on_server_msgs(&c, 10), "the scene lamp is visible");
    for _ in 0..3 {
        app.dashboards_shown(false, 0);
    }
    app.dashboards_shown(true, 0);
    app.set_active_floor(Some(0));
    app.dashboards_shown(true, 0);
    s.send(change("light.bench_0", "off")).unwrap();
    assert!(
        !app.on_server_msgs(&c, 20),
        "hidden behind the dashboard page"
    );
    app.dashboards_shown(false, 0);
    app.set_active_floor(None);
    s.send(change("light.bench_0", "on")).unwrap();
    assert!(app.on_server_msgs(&c, 30), "visible again");
}
