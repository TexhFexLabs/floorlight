//! 1.3 editor additions (ADR 0067): holes in a floor slab (stairwells), stairs objects
//! and the floor-plan underlay command.

use floorlight_house::edit::{EditCommand, EditError, EditStack};
use floorlight_house::*;
use glam::Vec3;

fn minimal() -> House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

fn floor_area(h: &House) -> f32 {
    build_geometry(h).unwrap().floors[0].meshes.floor.area()
}

fn eg() -> FloorId {
    FloorId::from("eg")
}

const STAIRWELL: [(f32, f32); 4] = [(1.0, 1.0), (2.0, 1.0), (2.0, 3.0), (1.0, 3.0)];

#[test]
fn a_void_cuts_a_hole_into_its_room_slab() {
    let mut h = minimal();
    let before = floor_area(&h);
    h.floors[0].voids.push(FloorVoid {
        id: "v1".into(),
        points: STAIRWELL.to_vec(),
    });
    let after = floor_area(&h);
    assert!((before - after - 2.0).abs() < 1e-3, "{before} → {after}");
    // nothing of the slab is left inside the hole
    let geo = build_geometry(&h).unwrap();
    let m = &geo.floors[0].meshes.floor;
    for t in m.indices.as_chunks::<3>().0 {
        let c = t
            .iter()
            .map(|&i| Vec3::from(m.positions[i as usize]))
            .sum::<Vec3>()
            / 3.0;
        assert!(!(c.x > 1.0 && c.x < 2.0 && c.y > 1.0 && c.y < 3.0), "{c}");
    }
}

#[test]
fn a_void_outside_every_room_changes_nothing() {
    let mut h = minimal();
    let before = floor_area(&h);
    h.floors[0].voids.push(FloorVoid {
        id: "v1".into(),
        points: vec![(20.0, 20.0), (21.0, 20.0), (21.0, 21.0)],
    });
    assert!((floor_area(&h) - before).abs() < 1e-4);
}

#[test]
fn add_and_delete_void_are_undoable() {
    let mut h = minimal();
    let mut s = EditStack::new(10);
    s.apply(
        &mut h,
        EditCommand::AddVoid {
            floor: eg(),
            points: STAIRWELL.to_vec(),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].voids.len(), 1);
    let id = h.floors[0].voids[0].id.clone();
    s.apply(&mut h, EditCommand::DeleteVoid { floor: eg(), id })
        .unwrap();
    assert!(h.floors[0].voids.is_empty());
    s.undo(&mut h).unwrap();
    assert_eq!(h.floors[0].voids.len(), 1);
}

#[test]
fn a_void_must_lie_inside_one_room() {
    let mut h = minimal();
    let mut s = EditStack::new(10);
    let r = s.apply(
        &mut h,
        EditCommand::AddVoid {
            floor: eg(),
            points: vec![(4.0, 1.0), (7.0, 1.0), (7.0, 2.0), (4.0, 2.0)],
        },
    );
    assert!(
        matches!(r, Err(EditError::Refused(ref k)) if &**k == "void-outside-room"),
        "{r:?}"
    );
    let r = s.apply(
        &mut h,
        EditCommand::AddVoid {
            floor: eg(),
            points: vec![(1.0, 1.0), (1.0, 1.0), (1.0, 1.0)],
        },
    );
    assert!(matches!(r, Err(EditError::Refused(_))));
}

#[test]
fn stairs_climb_in_steps_of_at_most_19_cm() {
    let mut h = minimal();
    let mut o = h.floors[0].objects[0].clone();
    o.id = "stairs".into();
    o.kind = ObjectKind::Stairs;
    o.entity = None;
    o.size = (1.0, 3.0, 2.6);
    o.look = None;
    h.floors[0].objects.push(o.clone());
    let mut parts = Vec::new();
    object_parts(&o, &mut parts);
    assert_eq!(parts.len(), 14, "2.6 m / 0.19 m → 14 steps");
    // the steps rise along +y, the last one reaches the top (unit shapes span ±0.5)
    let hi = |p: &Part| p.local.transform_point3(Vec3::splat(0.5));
    let lo = |p: &Part| p.local.transform_point3(Vec3::splat(-0.5));
    let top = parts.iter().map(|p| hi(p).z).fold(f32::MIN, f32::max);
    assert!((top - 1.0).abs() < 1e-5);
    assert!(hi(&parts[0]).z < hi(&parts[13]).z);
    assert!(lo(&parts[0]).y < lo(&parts[13]).y);
    assert!(
        parts.iter().all(|p| lo(p).z.abs() < 1e-5),
        "solid steps from the floor"
    );
}

#[test]
fn underlay_command_sets_and_clears_it() {
    let mut h = minimal();
    let mut s = EditStack::new(10);
    let u = Underlay {
        asset: "0f".repeat(32).into(),
        px: (800, 600),
        origin: (0.0, 4.0),
        m_per_px: 0.01,
        rotation_deg: 0.0,
        opacity: 0.6,
        locked: false,
    };
    s.apply(
        &mut h,
        EditCommand::SetUnderlay {
            floor: eg(),
            underlay: Some(u.clone()),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].underlay.as_ref(), Some(&u));
    s.apply(
        &mut h,
        EditCommand::SetUnderlay {
            floor: eg(),
            underlay: None,
        },
    )
    .unwrap();
    assert!(h.floors[0].underlay.is_none());
    s.undo(&mut h).unwrap();
    assert_eq!(h.floors[0].underlay.as_ref(), Some(&u));
}
