//! `cargo xtask gen-bench-house`: the SPEC §7 reference scene as `examples/houses/bench.ron`.

use floorlight_house::House;
use std::collections::BTreeMap;
use std::path::Path;

use floorlight_house::{
    Entity, Floor, FloorId, Hinge, LampKind, NodeId, Object, ObjectId, ObjectKind, Opening,
    OpeningId, OpeningKind, Room, RoomId, SCHEMA_VERSION, SensorKind, Swing, Units, View, Wall,
    WallId,
};

/// Rooms per floor: 7 × 6 gives 97 walls per floor, ~200 for two floors (SPEC §7).
/// (The step plan's 10 × 8 grid would give ~356 walls, far above the reference scene.)
const COLS: usize = 7;
const ROWS: usize = 6;
const FLOOR_HEIGHT: f32 = 2.6;
const SLAB: f32 = 0.3;
const EXTERIOR: f32 = 0.24;
const INTERIOR: f32 = 0.115;
/// Per floor: lamps, sensors, switch-bound appliances, unbound furniture (= 150 objects).
const PER_FLOOR: (usize, usize, usize, usize) = (20, 30, 25, 75);

/// Deterministic xorshift64 (no `rand` dependency).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x2545_F491_4F6C_DD1D | 1)
    }

    fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        round2(lo + (hi - lo) * self.unit())
    }

    fn index(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n - 1)
    }
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn cumulative(rng: &mut Rng, n: usize) -> Vec<f32> {
    let mut v = vec![0.0];
    for _ in 0..n {
        let last = *v.last().unwrap_or(&0.0);
        v.push(round2(last + rng.range(3.0, 5.0)));
    }
    v
}

fn node(c: usize, r: usize) -> NodeId {
    NodeId::from(format!("n{c}_{r}").as_str())
}

/// Counters for globally unique object ids and entity ids.
#[derive(Default)]
struct Counters {
    lamp: usize,
    sensor: usize,
    appliance: usize,
    furniture: usize,
}

fn floor(rng: &mut Rng, id: &str, name: &str, elevation: f32, n: &mut Counters) -> Floor {
    let xs = cumulative(rng, COLS);
    let ys = cumulative(rng, ROWS);
    let mut nodes = BTreeMap::new();
    for (c, &x) in xs.iter().enumerate() {
        for (r, &y) in ys.iter().enumerate() {
            nodes.insert(node(c, r), (x, y));
        }
    }

    let mut walls = Vec::new();
    let mut opening = 0;
    let mut wall = |wid: String, from: NodeId, to: NodeId, len: f32, exterior: bool, door: bool| {
        let mut openings = Vec::new();
        if exterior && len >= 2.0 {
            openings.push(Opening {
                id: OpeningId::from(format!("{id}.o{opening}").as_str()),
                kind: OpeningKind::Window,
                offset: round2((len - 1.2) / 2.0),
                width: 1.2,
                sill: 0.9,
                height: 1.2,
                hinge: Hinge::Left,
                swing: Swing::Inward,
                contact: None,
                contact_right: None,
            });
            opening += 1;
        } else if !exterior && door {
            openings.push(Opening {
                id: OpeningId::from(format!("{id}.o{opening}").as_str()),
                kind: OpeningKind::Door,
                offset: round2((len - 0.9) / 2.0),
                width: 0.9,
                sill: 0.0,
                height: 2.1,
                hinge: if opening % 2 == 0 {
                    Hinge::Left
                } else {
                    Hinge::Right
                },
                swing: Swing::Inward,
                contact: None,
                contact_right: None,
            });
            opening += 1;
        }
        walls.push(Wall {
            id: WallId::from(format!("{id}.{wid}").as_str()),
            from,
            to,
            thickness: if exterior { EXTERIOR } else { INTERIOR },
            height: None,
            openings,
        });
    };
    for r in 0..=ROWS {
        for c in 0..COLS {
            let exterior = r == 0 || r == ROWS;
            wall(
                format!("h{c}_{r}"),
                node(c, r),
                node(c + 1, r),
                xs[c + 1] - xs[c],
                exterior,
                (c + r) % 2 == 0,
            );
        }
    }
    for c in 0..=COLS {
        for r in 0..ROWS {
            let exterior = c == 0 || c == COLS;
            wall(
                format!("v{c}_{r}"),
                node(c, r),
                node(c, r + 1),
                ys[r + 1] - ys[r],
                exterior,
                (c + r) % 2 == 1,
            );
        }
    }

    let mut rooms = Vec::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            rooms.push(Room {
                power: None,
                scenes: Vec::new(),
                vacuum_segment: None,
                id: RoomId::from(format!("{id}.r{c}_{r}").as_str()),
                name: format!("Room {c}/{r}"),
                boundary: vec![
                    node(c, r),
                    node(c + 1, r),
                    node(c + 1, r + 1),
                    node(c, r + 1),
                ],
                climate: None,
                occupancy: None,
                outdoor: false,
            });
        }
    }

    // A random point inside a random room, keeping `margin` from the walls.
    let spot = |rng: &mut Rng, margin: f32| {
        let (c, r) = (rng.index(COLS), rng.index(ROWS));
        (
            rng.range(xs[c] + margin, xs[c + 1] - margin),
            rng.range(ys[r] + margin, ys[r + 1] - margin),
        )
    };
    let mut objects = Vec::new();
    let (lamps, sensors, appliances, furniture) = PER_FLOOR;
    for _ in 0..lamps {
        let (x, y) = spot(rng, 0.5);
        let (kind, z, size) = match n.lamp % 3 {
            0 => (LampKind::Ceiling, FLOOR_HEIGHT - 0.15, (0.4, 0.4, 0.1)),
            1 => (LampKind::FloorLamp, 0.0, (0.3, 0.3, 1.6)),
            _ => (LampKind::TableLamp, 0.75, (0.2, 0.2, 0.4)),
        };
        objects.push(Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id: ObjectId::from(format!("lamp{}", n.lamp).as_str()),
            kind: ObjectKind::Lamp(kind),
            pos: (x, y, z),
            yaw: 0.0,
            size,
            entity: Some(Entity(format!("light.bench_{}", n.lamp).into())),
            overlay: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            look: None,
            server: None,
            fov: None,
            targets: Vec::new(),
        });
        n.lamp += 1;
    }
    for _ in 0..sensors {
        let (x, y) = spot(rng, 0.3);
        objects.push(Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id: ObjectId::from(format!("sensor{}", n.sensor).as_str()),
            kind: ObjectKind::Sensor(SensorKind::Climate),
            pos: (x, y, 1.5),
            yaw: 0.0,
            size: (0.08, 0.08, 0.08),
            entity: Some(Entity(format!("sensor.bench_{}", n.sensor).into())),
            overlay: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            look: None,
            server: None,
            fov: None,
            targets: Vec::new(),
        });
        n.sensor += 1;
    }
    for _ in 0..appliances {
        let (x, y) = spot(rng, 0.6);
        objects.push(Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id: ObjectId::from(format!("appliance{}", n.appliance).as_str()),
            kind: ObjectKind::Preset("appliance".into()),
            pos: (x, y, 0.0),
            yaw: rng.range(0.0, 4.0).floor() * 90.0,
            size: (0.6, 0.6, 0.9),
            entity: Some(Entity(format!("switch.bench_{}", n.appliance).into())),
            overlay: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            look: None,
            server: None,
            fov: None,
            targets: Vec::new(),
        });
        n.appliance += 1;
    }
    for _ in 0..furniture {
        let (x, y) = spot(rng, 1.0);
        let size = (
            rng.range(0.4, 2.0),
            rng.range(0.4, 1.0),
            rng.range(0.4, 1.0),
        );
        objects.push(Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id: ObjectId::from(format!("furniture{}", n.furniture).as_str()),
            kind: ObjectKind::Box,
            pos: (x, y, 0.0),
            yaw: rng.range(0.0, 4.0).floor() * 90.0,
            size,
            entity: None,
            overlay: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            look: None,
            server: None,
            fov: None,
            targets: Vec::new(),
        });
        n.furniture += 1;
    }

    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from(id),
        name: name.into(),
        elevation,
        height: FLOOR_HEIGHT,
        nodes,
        walls,
        rooms,
        objects,
        measurements: Vec::new(),
        roof: None,
    }
}

/// The live sensor of the `idle-live` bench, on the ground floor's first room.
pub const BENCH_LIVE_SENSOR: &str = "sensor.bench_live_temp";

/// The reference scene: 2 floors, ~200 walls, 300 objects, 150 bound entities.
pub fn bench_house(seed: u64) -> House {
    let mut rng = Rng::new(seed);
    let mut n = Counters::default();
    let mut eg = floor(&mut rng, "eg", "Ground floor", 0.0, &mut n);
    // the visible badge of the `idle-live` bench (P4.1.2)
    if let Some(r) = eg.rooms.first_mut() {
        r.climate = Some(floorlight_house::RoomClimate {
            temperature: Some(floorlight_house::Entity(BENCH_LIVE_SENSOR.into())),
            ..Default::default()
        });
    }
    let og = floor(&mut rng, "og", "Upper floor", FLOOR_HEIGHT + SLAB, &mut n);
    let views = [&eg, &og]
        .iter()
        .map(|f| {
            let (mx, my) = f
                .nodes
                .values()
                .fold((0.0f32, 0.0f32), |(a, b), &(x, y)| (a.max(x), b.max(y)));
            View {
                name: format!("Home {}", f.id),
                floor: f.id.clone(),
                target: (round2(mx / 2.0), round2(my / 2.0), f.elevation),
                yaw: 45.0,
                pitch: 55.0,
                dist: round2(mx.max(my) * 1.4),
                home: false,
            }
        })
        .collect();
    House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: SCHEMA_VERSION,
        name: "Bench reference house".into(),
        north_deg: 0.0,
        units: Units::Metric,
        floors: vec![eg, og],
        views,
        triggers: Vec::new(),
    }
}

/// Writes `examples/houses/bench.ron` below `repo`.
pub fn write_bench_house(repo: &Path) -> Result<std::path::PathBuf, String> {
    let path = repo.join("examples/houses/bench.ron");
    floorlight_house::io::save(&path, &bench_house(42)).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use floorlight_house::{ObjectKind, from_ron_str, to_ron_string};

    use super::*;

    #[test]
    fn bench_house_matches_reference_scale() {
        let h = bench_house(42);
        assert_eq!(h.floors.len(), 2);
        let walls: usize = h.floors.iter().map(|f| f.walls.len()).sum();
        assert!((180..=220).contains(&walls), "{walls} walls");
        let objects: Vec<_> = h.floors.iter().flat_map(|f| &f.objects).collect();
        assert_eq!(objects.len(), 300);
        let lamps = objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Lamp(_)))
            .count();
        let sensors = objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Sensor(_)))
            .count();
        assert_eq!((lamps, sensors), (40, 60));
        let entities: HashSet<_> = objects.iter().filter_map(|o| o.entity.as_ref()).collect();
        assert_eq!(entities.len(), 150);
        let bound = objects.iter().filter(|o| o.entity.is_some()).count();
        assert_eq!(bound, 150, "every entity is bound exactly once");
    }

    #[test]
    fn bench_house_is_valid_and_deterministic() {
        let text = to_ron_string(&bench_house(42));
        assert_eq!(from_ron_str(&text).unwrap(), bench_house(42));
        assert_eq!(text, to_ron_string(&bench_house(42)));
        assert_ne!(text, to_ron_string(&bench_house(7)), "the seed matters");
    }

    #[test]
    fn first_room_shows_the_live_sensor() {
        let h = bench_house(42);
        let c = h.floors[0].rooms[0].climate.as_ref().unwrap();
        assert_eq!(
            c.temperature.as_ref().unwrap().0.as_ref(),
            BENCH_LIVE_SENSOR
        );
        assert!(h.floors[1].rooms.iter().all(|r| r.climate.is_none()));
    }

    #[test]
    fn rooms_are_3_to_5_m() {
        let h = bench_house(42);
        let f = &h.floors[0];
        for r in &f.rooms {
            let xs: Vec<f32> = r.boundary.iter().map(|n| f.nodes[n].0).collect();
            let w = xs.iter().cloned().fold(f32::MIN, f32::max)
                - xs.iter().cloned().fold(f32::MAX, f32::min);
            assert!((3.0..=5.0).contains(&w), "room {} is {w} m wide", r.id);
        }
    }
}
