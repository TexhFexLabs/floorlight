//! The overlay layout solver and the selection rules (P4.1.1). Pure, no GPU.

use floorlight_core::Replica;
use floorlight_house::{House, OverlayVisibility, from_ron_str};
use floorlight_protocol::EntityRef;
use floorlight_render::{CameraPose, OrbitCamera};
use floorlight_ui::app::state::house_bounds;
use floorlight_ui::overlay::*;
use glam::{Vec2, Vec3};

const MAX: f32 = OVERLAY_MAX_DIST_M;

fn cand(id: u32, x: f32, y: f32, w: f32, h: f32, priority: u8) -> Candidate {
    Candidate {
        id: OverlayId(id),
        anchor: Vec2::new(x, y),
        centre: Vec2::new(x, y),
        alts: [None],
        size: Vec2::new(w, h),
        priority,
        dist: 5.0,
    }
}

fn ids(p: &[Placement]) -> Vec<u32> {
    let mut v: Vec<u32> = p.iter().map(|p| p.id.0).collect();
    v.sort_unstable();
    v
}

#[test]
fn fade_is_full_until_sixty_percent() {
    let mut l = OverlayLayout::new();
    let mut c = cand(0, 100.0, 100.0, 10.0, 10.0, 1);
    c.dist = 0.6 * MAX;
    assert_eq!(l.solve(&[c], MAX)[0].alpha, 1.0);
    c.dist = 0.8 * MAX;
    let a = l.solve(&[c], MAX)[0].alpha;
    assert!((a - 0.5).abs() < 1e-4, "{a}");
    c.dist = MAX;
    assert!(l.solve(&[c], MAX).is_empty());
}

#[test]
fn lower_priority_is_hidden_on_overlap() {
    let mut l = OverlayLayout::new();
    let a = cand(0, 100.0, 100.0, 100.0, 40.0, 20);
    let b = cand(1, 150.0, 100.0, 100.0, 40.0, 10);
    assert_eq!(ids(l.solve(&[b, a], MAX)), vec![0]);
}

#[test]
fn mirrored_candidate_used_before_hiding() {
    let mut l = OverlayLayout::new();
    let a = cand(0, 100.0, 100.0, 100.0, 40.0, 20);
    let mut b = cand(1, 150.0, 100.0, 100.0, 40.0, 10);
    // the mirrored side is free: b moves there
    b.alts = [Some(Vec2::new(300.0, 100.0))];
    let placed = l.solve(&[a, b], MAX).to_vec();
    let pb = placed
        .iter()
        .find(|p| p.id.0 == 1)
        .expect("b on its mirrored side");
    assert!(pb.mirrored);
    assert_eq!(
        (pb.min, pb.max),
        (Vec2::new(250.0, 80.0), Vec2::new(350.0, 120.0))
    );
    assert!(!placed.iter().find(|p| p.id.0 == 0).unwrap().mirrored);
    // it stays mirrored while that side is free, even when the primary clears
    let moved = cand(0, 100.0, 300.0, 100.0, 40.0, 20);
    let pb = *l
        .solve(&[moved, b], MAX)
        .iter()
        .find(|p| p.id.0 == 1)
        .unwrap();
    assert!(pb.mirrored, "no flip back while the mirrored side is free");
    // both sides blocked: hidden
    let mut l = OverlayLayout::new();
    b.alts = [Some(Vec2::new(60.0, 100.0))];
    assert_eq!(ids(l.solve(&[a, b], MAX)), vec![0]);
}

#[test]
fn snapshot_overlap_resolution() {
    // rows of equal priorities, a cluster and two that only touch
    let cands = [
        cand(0, 100.0, 100.0, 120.0, 40.0, 10),
        cand(1, 200.0, 100.0, 120.0, 40.0, 10),
        cand(2, 300.0, 100.0, 120.0, 40.0, 10),
        cand(3, 400.0, 100.0, 120.0, 40.0, 10),
        cand(4, 500.0, 300.0, 80.0, 30.0, 20),
        cand(5, 520.0, 310.0, 80.0, 30.0, 50),
        cand(6, 540.0, 320.0, 80.0, 30.0, 40),
        cand(7, 600.0, 300.0, 80.0, 30.0, 10),
        cand(8, 100.0, 500.0, 100.0, 40.0, 30),
        cand(9, 200.0, 500.0, 100.0, 40.0, 30),
        cand(10, 150.0, 470.0, 60.0, 20.0, 60),
        cand(11, 700.0, 500.0, 60.0, 20.0, 1),
    ];
    let mut l = OverlayLayout::new();
    let got = format!("{:#?}\n", l.solve(&cands, MAX));
    // the same input gives the same output, in any order
    let mut rev = cands;
    rev.reverse();
    assert_eq!(format!("{:#?}\n", l.solve(&rev, MAX)), got);
    let path = format!(
        "{}/tests/snapshots/overlap_resolution.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("no snapshot at {path}; run with UPDATE_SNAPSHOTS=1"));
    assert_eq!(got, want, "placements differ from {path}");
}

#[test]
fn hysteresis_keeps_the_shown_one() {
    let mut l = OverlayLayout::new();
    // A at x 0..100; B (higher priority) left of it at x -100..0 + shift
    let a = cand(0, 50.0, 100.0, 100.0, 40.0, 10);
    let b_at = |overlap: f32| cand(1, -50.0 + overlap, 100.0, 100.0, 40.0, 20);
    assert_eq!(ids(l.solve(&[a], MAX)), vec![0]);
    assert_eq!(
        ids(l.solve(&[a, b_at(3.0)], MAX)),
        vec![0, 1],
        "3 px: A stays"
    );
    assert_eq!(ids(l.solve(&[a, b_at(5.0)], MAX)), vec![1], "5 px: A hides");
    // back by 3 px: overlap 2 px, A stays hidden
    assert_eq!(ids(l.solve(&[a, b_at(2.0)], MAX)), vec![1]);
    // a gap of 3 px is not enough
    assert_eq!(ids(l.solve(&[a, b_at(-3.0)], MAX)), vec![1]);
    // a gap of 4 px is
    assert_eq!(ids(l.solve(&[a, b_at(-4.0)], MAX)), vec![0, 1]);
}

struct TestWidget {
    anchor: Vec3,
    priority: u8,
    importance: Importance,
    visibility: OverlayVisibility,
    floor: usize,
    active_entity: Option<EntityRef>,
    entities: Vec<EntityRef>,
}

impl TestWidget {
    fn at(anchor: Vec3, priority: u8) -> Self {
        Self {
            anchor,
            priority,
            importance: Importance::Normal,
            visibility: OverlayVisibility::Always,
            floor: 0,
            active_entity: None,
            entities: vec![],
        }
    }
}

impl OverlayWidget for TestWidget {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        self.priority
    }
    fn importance(&self, _: &Replica) -> Importance {
        self.importance
    }
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(100.0, 40.0)
    }
    fn ui(&self, _: &mut egui::Ui, _: &mut OverlayCtx<'_>) {}
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }
    fn visibility(&self) -> OverlayVisibility {
        self.visibility
    }
    fn active(&self, replica: &Replica) -> bool {
        self.active_entity
            .as_ref()
            .and_then(|e| replica.view(e))
            .is_some_and(|s| &*s.state == "playing")
    }
}

fn devices_house() -> House {
    from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap()
}

fn object_widgets(house: &House, n: usize) -> Vec<Box<dyn OverlayWidget>> {
    let f = &house.floors[0];
    f.objects
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, o)| {
            let a = Vec3::new(o.pos.0, o.pos.1, f.elevation + o.pos.2 + o.size.2);
            Box::new(TestWidget::at(a, (i * 7 % 5) as u8)) as Box<dyn OverlayWidget>
        })
        .collect()
}

fn view(replica: &Replica) -> OverlayView<'_> {
    OverlayView {
        replica,
        density: MarkerDensity::All,
        active_floor: None,
        exploded: false,
        max_dist: MAX,
        label_dist: 12.0,
    }
}

/// How far the camera wobbles back and forth on every step (inertia, float noise).
const WOBBLE_DEG: f32 = 0.3;

/// One 360° orbit in 0.25° steps with `wobble`. Returns (overlap onsets between the raw
/// rects, visibility changes of the placements).
fn sweep(house: &House, wobble: f32) -> (u32, u32) {
    let mut set = OverlaySet::with_widgets(house, object_widgets(house, 8));
    assert_eq!(set.len(), 8);
    let mut camera = OrbitCamera::framing(house_bounds(house).unwrap());
    let base = camera.pose();
    let replica = Replica::new();
    let viewport = Vec2::new(800.0, 600.0);
    let mut shown_prev: Option<[bool; 8]> = None;
    let mut overlap_prev = [[false; 8]; 8];
    let (mut onsets, mut changes) = (0u32, 0u32);
    let mut rects = [None::<(Vec2, Vec2)>; 8];
    for step in 0..(360 * 4) {
        let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
        camera.set_pose(CameraPose {
            yaw_deg: base.yaw_deg + step as f32 * 0.25 + wobble * sign,
            ..base
        });
        let vp = camera.view_proj(viewport);
        for (i, (_, w)) in set.iter().enumerate() {
            rects[i] = floorlight_ui::app::state::project(vp, w.anchor(), viewport)
                .map(|c| (c - Vec2::new(50.0, 20.0), c + Vec2::new(50.0, 20.0)));
        }
        for i in 0..8 {
            for j in (i + 1)..8 {
                let o = match (rects[i], rects[j]) {
                    (Some(a), Some(b)) => {
                        a.0.x < b.1.x && b.0.x < a.1.x && a.0.y < b.1.y && b.0.y < a.1.y
                    }
                    _ => false,
                };
                onsets += u32::from(o && !overlap_prev[i][j]);
                overlap_prev[i][j] = o;
            }
        }
        let mut shown = [false; 8];
        for p in set.update(&camera, viewport, view(&replica)) {
            shown[p.id.0 as usize] = true;
        }
        if let Some(prev) = shown_prev {
            changes += prev.iter().zip(&shown).filter(|(a, b)| a != b).count() as u32;
        }
        shown_prev = Some(shown);
    }
    (onsets, changes)
}

/// With a wobbling camera, each overlay's visibility changes at most twice per overlap
/// that the smooth orbit produces: an edge that passes back and forth does not flicker.
#[test]
fn orbit_sweep_has_no_flicker() {
    let house = devices_house();
    let (onsets, _) = sweep(&house, 0.0);
    let (_, changes) = sweep(&house, WOBBLE_DEG);
    assert!(onsets > 0, "the sweep must produce overlaps");
    assert!(
        changes <= 2 * onsets,
        "{changes} visibility changes for {onsets} overlap onsets"
    );
}

#[test]
fn density_and_visibility_filter() {
    let house = devices_house();
    let o = &house.floors[0].objects[0];
    let a = Vec3::new(o.pos.0, o.pos.1, o.pos.2);
    let far = |dx: f32| a + Vec3::new(dx, 0.0, 0.0);
    let mut never = TestWidget::at(far(0.0), 1);
    never.visibility = OverlayVisibility::Never;
    let media = EntityRef::new(floorlight_protocol::SourceId(0), "media_player.x");
    let mut when = TestWidget::at(far(1.5), 1);
    when.visibility = OverlayVisibility::WhenActive;
    when.active_entity = Some(media.clone());
    let normal = TestWidget::at(far(3.0), 1);
    let mut important = TestWidget::at(far(4.5), 1);
    important.importance = Importance::Important;
    let mut set = OverlaySet::with_widgets(
        &house,
        vec![
            Box::new(never),
            Box::new(when),
            Box::new(normal),
            Box::new(important),
        ],
    );
    let mut camera = OrbitCamera::framing(house_bounds(&house).unwrap());
    camera.set_pose(CameraPose {
        target: far(2.25),
        yaw_deg: 0.0,
        pitch_deg: 60.0,
        distance: 14.0,
    });
    let vp = Vec2::new(1600.0, 900.0);
    let mut replica = Replica::new();
    let got = |set: &mut OverlaySet, v: OverlayView<'_>| ids(set.update(&camera, vp, v));
    assert_eq!(
        got(&mut set, view(&replica)),
        vec![2, 3],
        "Never and idle WhenActive out"
    );
    replica.apply(
        &floorlight_protocol::ServerMsg::Snapshot {
            entities: vec![(
                media.clone(),
                floorlight_protocol::EntityState {
                    state: "playing".into(),
                    attributes: vec![],
                    last_changed: 0.0,
                    last_updated: 0.0,
                },
            )],
        },
        0,
    );
    assert_eq!(
        got(&mut set, view(&replica)),
        vec![1, 2, 3],
        "playing shows"
    );
    let mut v = view(&replica);
    v.density = MarkerDensity::None;
    assert!(got(&mut set, v).is_empty());
    v.density = MarkerDensity::Important;
    assert_eq!(got(&mut set, v), vec![3]);
    let mut v = view(&replica);
    v.exploded = true;
    assert_eq!(got(&mut set, v), vec![3]);
    let mut v = view(&replica);
    v.active_floor = Some(1);
    assert!(got(&mut set, v).is_empty(), "another floor");
}

/// Owner test 1.3.0-rc.1 (phone): callouts stuck out of the screen edge, cut off. A side
/// that does not fit the bounds is not used: the mirrored side is tried, else the
/// overlay hides.
#[test]
fn overlays_stay_inside_the_bounds() {
    let mut l = OverlayLayout::new();
    l.set_bounds(Vec2::ZERO, Vec2::new(390.0, 800.0));
    // sticks out on the left, its mirrored side fits
    let mut a = cand(0, 20.0, 100.0, 120.0, 40.0, 1);
    a.alts = [Some(Vec2::new(120.0, 100.0))];
    // sticks out on the right, no mirrored side
    let b = cand(1, 380.0, 300.0, 120.0, 40.0, 1);
    // fits
    let c = cand(2, 200.0, 500.0, 120.0, 40.0, 1);
    let placed = l.solve(&[a, b, c], MAX).to_vec();
    assert_eq!(ids(&placed), vec![0, 2]);
    let a = placed.iter().find(|p| p.id.0 == 0).unwrap();
    assert!(a.mirrored);
    assert!(a.min.x >= 0.0);
    // without bounds nothing is dropped (the default)
    let mut l = OverlayLayout::new();
    let b = cand(1, 380.0, 300.0, 120.0, 40.0, 1);
    assert_eq!(l.solve(&[b], MAX).len(), 1);
}

/// Owner test 1.3.0-rc.1: callouts lay under the tool group. Keep-out areas block a
/// side like a placed overlay.
#[test]
fn overlays_keep_clear_of_the_chrome() {
    let mut l = OverlayLayout::new();
    l.set_keep_out([(Vec2::new(320.0, 80.0), Vec2::new(380.0, 400.0))]);
    let mut a = cand(0, 330.0, 200.0, 100.0, 40.0, 1);
    a.alts = [Some(Vec2::new(200.0, 200.0))];
    let b = cand(1, 350.0, 300.0, 40.0, 20.0, 1);
    let placed = l.solve(&[a, b], MAX).to_vec();
    assert_eq!(ids(&placed), vec![0]);
    assert!(placed[0].mirrored);
}
