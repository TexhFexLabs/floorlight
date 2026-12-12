//! Wall footprints and extrusion: joins without gaps or overlaps.

use std::collections::BTreeMap;

use floorlight_house::*;
use glam::Vec2;
use proptest::prelude::*;

fn floor(nodes: &[(&str, (f32, f32))], walls: &[(&str, &str, &str, f32)]) -> Floor {
    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("f"),
        name: "f".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: nodes
            .iter()
            .map(|(id, p)| (NodeId::from(*id), *p))
            .collect::<BTreeMap<_, _>>(),
        walls: walls
            .iter()
            .map(|(id, a, b, t)| Wall {
                id: WallId::from(*id),
                from: NodeId::from(*a),
                to: NodeId::from(*b),
                thickness: *t,
                height: None,
                openings: vec![],
            })
            .collect(),
        rooms: vec![],
        objects: vec![],
        measurements: vec![],
        roof: None,
    }
}

fn signed_area(p: &[Vec2]) -> f32 {
    let n = p.len();
    (0..n).map(|i| p[i].perp_dot(p[(i + 1) % n])).sum::<f32>() / 2.0
}

fn inside(p: &[Vec2], q: Vec2) -> bool {
    let mut c = false;
    let n = p.len();
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    (d1 > 1e-6 && d2 < -1e-6 || d1 < -1e-6 && d2 > 1e-6)
        && (d3 > 1e-6 && d4 < -1e-6 || d3 < -1e-6 && d4 > 1e-6)
}

fn is_simple(p: &[Vec2]) -> bool {
    let n = p.len();
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segments_cross(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                return false;
            }
        }
    }
    true
}

/// Samples a grid over the bounding box. Returns (covered at least once, covered twice or more).
/// The grid is offset unevenly in x and y, so samples do not fall on shared diagonal edges.
fn raster(polys: &[Vec<Vec2>], cell: f32) -> (usize, usize) {
    let all: Vec<Vec2> = polys.iter().flatten().copied().collect();
    let min = all.iter().fold(Vec2::splat(f32::MAX), |a, &b| a.min(b));
    let max = all.iter().fold(Vec2::splat(f32::MIN), |a, &b| a.max(b));
    let bbs: Vec<(Vec2, Vec2)> = polys
        .iter()
        .map(|p| {
            (
                p.iter().fold(Vec2::splat(f32::MAX), |a, &b| a.min(b)),
                p.iter().fold(Vec2::splat(f32::MIN), |a, &b| a.max(b)),
            )
        })
        .collect();
    let (mut once, mut twice) = (0, 0);
    let mut y = min.y + cell * 0.61;
    while y < max.y {
        let mut x = min.x + cell * 0.37;
        while x < max.x {
            let q = Vec2::new(x, y);
            let n = polys
                .iter()
                .zip(&bbs)
                .filter(|(p, (lo, hi))| q.cmpge(*lo).all() && q.cmple(*hi).all() && inside(p, q))
                .count();
            if n >= 1 {
                once += 1;
            }
            if n >= 2 {
                twice += 1;
            }
            x += cell;
        }
        y += cell;
    }
    (once, twice)
}

fn polys(f: &Floor) -> Vec<Vec<Vec2>> {
    wall_footprints(f)
        .unwrap()
        .into_iter()
        .map(|(_, p)| p)
        .collect()
}

#[test]
fn single_wall_is_box() {
    let f = floor(
        &[("a", (0.0, 0.0)), ("b", (4.0, 0.0))],
        &[("w", "a", "b", 0.2)],
    );
    let fp = polys(&f);
    assert_eq!(fp[0].len(), 4);
    assert!((signed_area(&fp[0]) - 0.8).abs() < 1e-5);
    let wm = build_wall_mesh(&f).unwrap();
    let mut corners: Vec<[i32; 3]> = wm
        .mesh
        .positions
        .iter()
        .map(|p| {
            [
                (p[0] * 1000.0) as i32,
                (p[1] * 1000.0) as i32,
                (p[2] * 1000.0) as i32,
            ]
        })
        .collect();
    corners.sort_unstable();
    corners.dedup();
    assert_eq!(corners.len(), 8);
    assert_eq!(wm.walls.len(), 1);
    assert_eq!(wm.walls[0].1, 0..wm.mesh.indices.len() as u32);
    assert!(
        wm.mesh
            .positions
            .iter()
            .all(|p| p[2] == 0.0 || (p[2] - 2.5).abs() < 1e-6)
    );
    assert_eq!(wm.mesh.positions.len(), wm.mesh.normals.len());
    assert_eq!(wm.mesh.positions.len(), wm.mesh.wall_index.len());
}

#[test]
fn l_corner_has_no_gap_or_overlap() {
    let f = floor(
        &[("a", (4.0, 0.0)), ("c", (0.0, 0.0)), ("b", (0.0, 3.0))],
        &[("w1", "a", "c", 0.2), ("w2", "c", "b", 0.2)],
    );
    let fp = polys(&f);
    let sum: f32 = fp.iter().map(|p| signed_area(p)).sum();
    // L shape: outer square corner at (-0.1, -0.1)
    let expected = 4.1 * 0.2 + 3.1 * 0.2 - 0.2 * 0.2;
    assert!((sum - expected).abs() < 1e-4, "{sum} vs {expected}");
    assert!(
        fp.iter()
            .flatten()
            .any(|p| p.distance(Vec2::new(-0.1, -0.1)) < 1e-5)
    );
    let (_, twice) = raster(&fp, 0.01);
    assert_eq!(twice, 0);
}

#[test]
fn t_and_cross_junctions_cover_center() {
    let t = floor(
        &[
            ("c", (0.0, 0.0)),
            ("e", (3.0, 0.0)),
            ("w", (-3.0, 0.0)),
            ("n", (0.0, 3.0)),
        ],
        &[
            ("we", "c", "e", 0.24),
            ("ww", "w", "c", 0.24),
            ("wn", "c", "n", 0.115),
        ],
    );
    let cross = floor(
        &[
            ("c", (0.0, 0.0)),
            ("e", (3.0, 0.0)),
            ("w", (-3.0, 0.0)),
            ("n", (0.0, 3.0)),
            ("s", (0.0, -3.0)),
        ],
        &[
            ("we", "c", "e", 0.24),
            ("ww", "w", "c", 0.24),
            ("wn", "c", "n", 0.24),
            ("ws", "s", "c", 0.24),
        ],
    );
    for f in [t, cross] {
        let fp = polys(&f);
        for p in &fp {
            assert!(signed_area(p) > 0.0, "CCW");
            assert!(is_simple(p));
        }
        // samples around the node centre are covered exactly once
        // (points off the diagonals: shared edges run along them)
        for dx in [-0.05f32, -0.01, 0.013, 0.047] {
            for dy in [-0.052f32, -0.011, 0.012, 0.049] {
                let n = fp.iter().filter(|p| inside(p, Vec2::new(dx, dy))).count();
                assert_eq!(n, 1, "({dx}, {dy}) covered {n} times");
            }
        }
        assert_eq!(raster(&fp, 0.01).1, 0);
    }
}

#[test]
fn straight_continuation_is_a_butt_joint() {
    let f = floor(
        &[("a", (0.0, 0.0)), ("b", (2.0, 0.0)), ("c", (5.0, 0.0))],
        &[("w1", "a", "b", 0.2), ("w2", "b", "c", 0.2)],
    );
    let fp = polys(&f);
    let sum: f32 = fp.iter().map(|p| signed_area(p)).sum();
    assert!((sum - 1.0).abs() < 1e-5);
}

#[test]
fn sharp_angle_is_beveled_and_bounded() {
    // 10° between the walls: a plain miter would reach ~11 × the thickness.
    let a = 10f32.to_radians();
    let f = floor(
        &[
            ("c", (0.0, 0.0)),
            ("a", (5.0, 0.0)),
            ("b", (5.0 * a.cos(), 5.0 * a.sin())),
        ],
        &[("w1", "c", "a", 0.2), ("w2", "c", "b", 0.2)],
    );
    let fp = polys(&f);
    for p in &fp {
        assert!(p.iter().all(|q| q.length() < 6.0 && q.is_finite()));
    }
    let behind = fp.iter().flatten().map(|q| q.x).fold(f32::MAX, f32::min);
    assert!(behind > -0.6, "outer tip bounded by the bevel: {behind}");
}

#[test]
fn too_short_wall_for_its_joins_errors() {
    // A 0.1 m wall between two thick walls cannot fit its mitered ends.
    let f = floor(
        &[
            ("a", (0.0, -3.0)),
            ("b", (0.0, 0.0)),
            ("c", (0.1, 0.0)),
            ("d", (0.1, 3.0)),
        ],
        &[
            ("w1", "a", "b", 0.5),
            ("w2", "b", "c", 0.5),
            ("w3", "c", "d", 0.5),
        ],
    );
    assert_eq!(
        wall_footprints(&f).unwrap_err(),
        GeometryError::DegenerateWall { id: "w2".into() }
    );
}

#[test]
fn mesh_ranges_follow_walls_and_normals_are_unit() {
    let f = floor(
        &[("a", (0.0, 0.0)), ("b", (4.0, 0.0)), ("c", (4.0, 3.0))],
        &[("w1", "a", "b", 0.2), ("w2", "b", "c", 0.2)],
    );
    let wm = build_wall_mesh(&f).unwrap();
    assert_eq!(wm.walls[0].1.end, wm.walls[1].1.start);
    assert_eq!(wm.walls[1].1.end as usize, wm.mesh.indices.len());
    for (wall_pos, (_, range)) in wm.walls.iter().enumerate() {
        for &i in &wm.mesh.indices[range.start as usize..range.end as usize] {
            assert_eq!(wm.mesh.wall_index[i as usize], wall_pos as u32);
        }
    }
    for n in &wm.mesh.normals {
        assert!((glam::Vec3::from(*n).length() - 1.0).abs() < 1e-5);
    }
    // triangles face outward: the top cap normal is +Z
    assert!(wm.mesh.normals.iter().any(|n| n[2] > 0.99));
}

#[test]
fn bench_house_walls_build() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/bench.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    for f in &h.floors {
        let wm = build_wall_mesh(f).unwrap();
        assert_eq!(wm.walls.len(), f.walls.len());
        assert!(wm.mesh.positions.iter().flatten().all(|v| v.is_finite()));
    }
}

#[test]
#[ignore = "timing; run in release in the bench job"]
fn bench_house_builds_fast() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/bench.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    let t0 = std::time::Instant::now();
    for f in &h.floors {
        build_wall_mesh(f).unwrap();
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("bench.ron walls: {ms:.2} ms");
    assert!(ms < 50.0, "{ms} ms");
}

/// A random lattice graph. `diag` adds at most one 45° diagonal per cell (uniform spacing).
fn lattice(spacing_x: &[f32], spacing_y: &[f32], edges: &[bool], diags: &[u8]) -> Floor {
    let xs: Vec<f32> = std::iter::once(0.0)
        .chain(spacing_x.iter().scan(0.0, |a, s| {
            *a += s;
            Some(*a)
        }))
        .collect();
    let ys: Vec<f32> = std::iter::once(0.0)
        .chain(spacing_y.iter().scan(0.0, |a, s| {
            *a += s;
            Some(*a)
        }))
        .collect();
    let (nx, ny) = (xs.len(), ys.len());
    let name = |i: usize, j: usize| format!("n{i}_{j}");
    let mut nodes = Vec::new();
    for (i, &x) in xs.iter().enumerate() {
        for (j, &y) in ys.iter().enumerate() {
            nodes.push((name(i, j), (x, y)));
        }
    }
    let mut walls = Vec::new();
    let mut k = 0;
    for j in 0..ny {
        for i in 0..nx - 1 {
            if edges[k % edges.len()] {
                walls.push((format!("h{i}_{j}"), name(i, j), name(i + 1, j)));
            }
            k += 1;
        }
    }
    for i in 0..nx {
        for j in 0..ny - 1 {
            if edges[k % edges.len()] {
                walls.push((format!("v{i}_{j}"), name(i, j), name(i, j + 1)));
            }
            k += 1;
        }
    }
    let mut c = 0;
    for i in 0..nx - 1 {
        for j in 0..ny - 1 {
            match diags.get(c).copied().unwrap_or(0) {
                1 => walls.push((format!("d{i}_{j}"), name(i, j), name(i + 1, j + 1))),
                2 => walls.push((format!("d{i}_{j}"), name(i + 1, j), name(i, j + 1))),
                _ => {}
            }
            c += 1;
        }
    }
    let nodes_ref: Vec<(&str, (f32, f32))> = nodes.iter().map(|(n, p)| (n.as_str(), *p)).collect();
    let walls_ref: Vec<(&str, &str, &str, f32)> = walls
        .iter()
        .map(|(w, a, b)| (w.as_str(), a.as_str(), b.as_str(), 0.24))
        .collect();
    let mut f = floor(&nodes_ref, &walls_ref);
    // drop nodes without walls
    let used: std::collections::HashSet<NodeId> = f
        .walls
        .iter()
        .flat_map(|w| [w.from.clone(), w.to.clone()])
        .collect();
    f.nodes.retain(|n, _| used.contains(n));
    f
}

/// The ideal union for uniform-thickness orthogonal graphs: each wall's rectangle, extended
/// by half the thickness at nodes with two or more walls.
fn ideal(f: &Floor) -> Vec<Vec<Vec2>> {
    let degree = |n: &NodeId| {
        f.walls
            .iter()
            .filter(|w| w.from == *n || w.to == *n)
            .count()
    };
    f.walls
        .iter()
        .map(|w| {
            let a = Vec2::from(f.nodes[&w.from]);
            let b = Vec2::from(f.nodes[&w.to]);
            let d = (b - a).normalize();
            let n = d.perp() * w.thickness / 2.0;
            let ea = if degree(&w.from) >= 2 {
                w.thickness / 2.0
            } else {
                0.0
            };
            let eb = if degree(&w.to) >= 2 {
                w.thickness / 2.0
            } else {
                0.0
            };
            let (a, b) = (a - d * ea, b + d * eb);
            vec![a - n, b - n, b + n, a + n]
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn proptest_random_orthogonal_graphs(
        sx in prop::collection::vec(1.0f32..3.0, 1..4),
        sy in prop::collection::vec(1.0f32..3.0, 1..4),
        edges in prop::collection::vec(any::<bool>(), 24),
    ) {
        let f = lattice(&sx, &sy, &edges, &[]);
        prop_assume!(!f.walls.is_empty());
        let fp = polys(&f);
        for p in &fp {
            prop_assert!(p.iter().all(|q| q.is_finite()));
            prop_assert!(signed_area(p) > 0.0);
            prop_assert!(is_simple(p));
        }
        let (got, twice) = raster(&fp, 0.02);
        let (want, _) = raster(&ideal(&f), 0.02);
        prop_assert!(twice * 1000 <= got, "overlap: {twice} of {got} samples");
        let diff = (got as f64 - want as f64).abs() / want as f64;
        prop_assert!(diff < 0.01, "union {got} vs ideal {want} ({:.2} %)", diff * 100.0);
    }

    #[test]
    fn proptest_random_45_degree_graphs(
        s in 1.5f32..3.0,
        n in 2usize..4,
        edges in prop::collection::vec(any::<bool>(), 24),
        diags in prop::collection::vec(0u8..3, 9),
    ) {
        let spacing = vec![s; n];
        let f = lattice(&spacing, &spacing, &edges, &diags);
        prop_assume!(!f.walls.is_empty());
        let fp = polys(&f);
        for p in &fp {
            prop_assert!(p.iter().all(|q| q.is_finite()));
            prop_assert!(signed_area(p) > 0.0);
            prop_assert!(is_simple(p));
        }
        let (got, twice) = raster(&fp, 0.02);
        prop_assert!(twice * 1000 <= got, "overlap: {twice} of {got} samples");
        // no gaps: every wall's centre line is covered, and so is every junction node
        // (free ends stop flush at their node, so those are not sampled)
        for (id, &p) in &f.nodes {
            let degree = f.walls.iter().filter(|w| w.from == *id || w.to == *id).count();
            if degree >= 2 {
                let q = Vec2::from(p) + Vec2::new(1e-3, 7e-4);
                prop_assert!(fp.iter().any(|poly| inside(poly, q)), "gap at node {id}");
            }
        }
        for w in &f.walls {
            let a = Vec2::from(f.nodes[&w.from]);
            let b = Vec2::from(f.nodes[&w.to]);
            for k in 1..20 {
                let q = a.lerp(b, k as f32 / 20.0) + Vec2::new(1e-3, 7e-4);
                prop_assert!(fp.iter().any(|p| inside(p, q)), "gap on {} at {q}", w.id);
            }
        }
    }
}

#[test]
#[ignore = "timing; run in release in the bench job"]
fn bench_house_full_geometry_fast() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/bench.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    let t0 = std::time::Instant::now();
    let geo = build_geometry(&h).unwrap();
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let tris: usize = geo
        .floors
        .iter()
        .map(|f| (f.walls.mesh.indices.len() + f.meshes.floor.indices.len()) / 3)
        .sum();
    let edges: usize = geo.floors.iter().map(|f| f.edges.len()).sum();
    println!("bench.ron full geometry: {ms:.2} ms, {tris} triangles, {edges} edges");
    assert!(ms < 50.0, "{ms} ms");
}
