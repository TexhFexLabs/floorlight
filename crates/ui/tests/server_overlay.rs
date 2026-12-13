//! Server object mini overlay tests (P4.4.4): CPU & RAM bars, worst-tile status dot,
//! offline state, warning marker at `Important` density, tap opening that server's
//! dashboard page, and unknown server id showing nothing.

use std::sync::Arc;

use floorlight_core::{IN_PROC_CAPACITY, Replica, Waker, in_proc_pair};
use floorlight_house::{House, Object, ObjectId, ObjectKind, from_ron_str};
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{ConnectionState, EntityRef, EntityState, ServerMsg, SourceId};
use floorlight_render::{OrbitCamera, Palette, object_instances};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::overlay::server::{ServerStatus, summary_for};
use floorlight_ui::overlay::{
    Importance, MarkerDensity, OVERLAY_MAX_DIST_M, OverlaySet, OverlayView,
};
use floorlight_ui::{DeviceRegistry, Gesture};
use glam::{Vec2, Vec3, Vec4};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn eref(id: &str) -> EntityRef {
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

fn zima_dashboards() -> Dashboards {
    Dashboards {
        servers: vec![ServerDash {
            id: "zima".into(),
            name: "ZimaBoard".into(),
            tiles: vec![
                Tile::new(Metric::CpuPercent, vec![eref("sensor.zima_cpu")]),
                Tile::new(Metric::RamPercent, vec![eref("sensor.zima_ram")]),
                Tile::new(Metric::Temperature, vec![eref("sensor.zima_temp")]),
            ],
        }],
    }
}

fn replica_with(dash: Dashboards, entries: &[(&str, &str)]) -> Replica {
    let mut r = Replica::new();
    r.apply(&ServerMsg::Dashboards(dash), 0);
    r.apply(
        &ServerMsg::Snapshot {
            entities: entries.iter().map(|(id, v)| (eref(id), st(v))).collect(),
        },
        0,
    );
    r
}

fn house_with_server(server_id: &str) -> House {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    h.floors[0].objects.push(Object {
        appliance: None,
        room_switch: true,
        motion: None,
        power: None,
        id: ObjectId("srv1".into()),
        kind: ObjectKind::Server,
        pos: (2.5, 2.0, 0.0),
        yaw: 0.0,
        size: (0.6, 0.8, 1.2),
        entity: None,
        overlay: None,
        fov: None,
        device: None,
        points: vec![],
        remote: None,
        station: None,
        look: None,
        server: Some(server_id.into()),
        targets: vec![],
    });
    h
}

fn project(vp: glam::Mat4, world: Vec3, viewport: Vec2) -> Vec2 {
    let c = vp * Vec4::new(world.x, world.y, world.z, 1.0);
    let ndc = c.truncate() / c.w;
    Vec2::new(
        (ndc.x * 0.5 + 0.5) * viewport.x,
        (0.5 - ndc.y * 0.5) * viewport.y,
    )
}

#[test]
fn bars_follow_cpu_and_ram() {
    let r = replica_with(
        zima_dashboards(),
        &[
            ("sensor.zima_cpu", "35"),
            ("sensor.zima_ram", "72"),
            ("sensor.zima_temp", "45"),
        ],
    );
    let sum = summary_for("zima", &r).expect("zima found");
    assert_eq!(sum.status, ServerStatus::Ok);
    assert!((sum.cpu.unwrap() - 0.35).abs() < 1e-4);
    assert!((sum.ram.unwrap() - 0.72).abs() < 1e-4);
}

#[test]
fn status_is_the_worst_tile_level() {
    let r_warn = replica_with(
        zima_dashboards(),
        &[
            ("sensor.zima_cpu", "30"),
            ("sensor.zima_ram", "50"),
            ("sensor.zima_temp", "74"), // Temperature warn = 70
        ],
    );
    assert_eq!(
        summary_for("zima", &r_warn).unwrap().status,
        ServerStatus::Warn
    );

    let r_crit = replica_with(
        zima_dashboards(),
        &[
            ("sensor.zima_cpu", "84"),  // Warn
            ("sensor.zima_ram", "96"),  // Crit (95)
            ("sensor.zima_temp", "50"), // Normal
        ],
    );
    assert_eq!(
        summary_for("zima", &r_crit).unwrap().status,
        ServerStatus::Crit
    );
}

#[test]
fn offline_when_all_unavailable() {
    let r = replica_with(
        zima_dashboards(),
        &[
            ("sensor.zima_cpu", "unavailable"),
            ("sensor.zima_ram", "unavailable"),
            ("sensor.zima_temp", "unknown"),
        ],
    );
    let sum = summary_for("zima", &r).unwrap();
    assert_eq!(sum.status, ServerStatus::Offline);
    assert_eq!(sum.cpu, None);
    assert_eq!(sum.ram, None);
}

#[test]
fn warning_shows_a_marker_at_important_density() {
    let house = house_with_server("zima");
    let dash = zima_dashboards();
    let mut set = OverlaySet::from_house_with_dashboards(
        &house,
        &DeviceRegistry::builtin(),
        Some(&dash),
        None,
    );
    let camera = OrbitCamera::framing(house_bounds(&house).unwrap());
    let vp = Vec2::new(800.0, 600.0);

    // At normal level: NOT Important, hidden at MarkerDensity::Important
    let r_ok = replica_with(
        dash.clone(),
        &[
            ("sensor.zima_cpu", "20"),
            ("sensor.zima_ram", "40"),
            ("sensor.zima_temp", "45"),
        ],
    );
    set.update(
        &camera,
        vp,
        OverlayView {
            replica: &r_ok,
            density: MarkerDensity::Important,
            active_floor: None,
            exploded: false,
            max_dist: OVERLAY_MAX_DIST_M,
            label_dist: 15.0,
        },
    );
    assert!(
        !set.shown()
            .iter()
            .any(|p| set.widget(p.id).priority() == 60),
        "healthy server hidden at Important density"
    );

    // At warn level: becomes Important and appears at MarkerDensity::Important
    let r_warn = replica_with(
        dash,
        &[
            ("sensor.zima_cpu", "85"),
            ("sensor.zima_ram", "40"),
            ("sensor.zima_temp", "45"),
        ],
    );
    let server_widget = set
        .iter()
        .find(|(_, w)| w.priority() == 60)
        .map(|(_, w)| w)
        .expect("server widget built");
    assert_eq!(server_widget.importance(&r_warn), Importance::Important);

    set.update(
        &camera,
        vp,
        OverlayView {
            replica: &r_warn,
            density: MarkerDensity::Important,
            active_floor: None,
            exploded: false,
            max_dist: OVERLAY_MAX_DIST_M,
            label_dist: 15.0,
        },
    );
    assert!(
        set.shown()
            .iter()
            .any(|p| set.widget(p.id).priority() == 60),
        "warn server shown at Important density"
    );
}

#[test]
fn tap_opens_that_servers_page() {
    let house = house_with_server("zima");
    let palette = Palette::blueprint_dark_placeholder();
    let objects = object_instances(&house, &palette);
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    app.set_scene(&house, &objects);

    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Dashboards(zima_dashboards()))
        .unwrap();
    app.on_server_msgs(&client, 0);

    let vp = Vec2::new(800.0, 600.0);
    let centre = Vec3::new(2.5, 2.0, 0.6);
    let px = project(app.camera.view_proj(vp), centre, vp);
    let out = app.on_gesture(Gesture::Tap(px), vp, &client, 10);
    assert_eq!(out.open_dashboard.as_deref(), Some("zima"));
    assert!(out.redraw);
    assert!(
        server.try_recv().is_none(),
        "ADR 0012: tapping a server opens its dashboard, never sends a toggle command"
    );
}

#[test]
fn unknown_server_id_shows_nothing() {
    let house = house_with_server("nonexistent");
    let dash = zima_dashboards();
    let r = replica_with(dash.clone(), &[("sensor.zima_cpu", "85")]);
    assert_eq!(summary_for("nonexistent", &r), None);

    let mut set = OverlaySet::from_house_with_dashboards(
        &house,
        &DeviceRegistry::builtin(),
        Some(&dash),
        None,
    );
    let camera = OrbitCamera::framing(house_bounds(&house).unwrap());
    set.update(
        &camera,
        Vec2::new(800.0, 600.0),
        OverlayView {
            replica: &r,
            density: MarkerDensity::All,
            active_floor: None,
            exploded: false,
            max_dist: OVERLAY_MAX_DIST_M,
            label_dist: 15.0,
        },
    );
    assert!(
        !set.shown()
            .iter()
            .any(|p| set.widget(p.id).priority() == 60),
        "unknown server id produces no placed overlay"
    );
}
