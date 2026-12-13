//! Owner decision E2 (2026-12-13): through the hub, a viewer only gets pictures of cameras
//! placed in the house (a camera object bound to the entity); a controller or an admin
//! still gets every camera the core knows (ADR 0068).

mod support;

use floorlight_protocol::{ClientMsg, EntityRef, ServerMsg, SourceId};
use floorlight_testkit::{MockEntity, MockHa, MockHubClient, Scenario};

const PLACED: &str = "camera.door";
const UNPLACED: &str = "camera.bedroom";

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([30, 90, 200]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

/// The minimal house with a camera object bound to [`PLACED`].
fn house_with_camera() -> String {
    support::MINIMAL.replace(
        "Object(id: \"sofa\"",
        "Object(id: \"cam\", kind: Camera, pos: (0.5, 0.5, 2.2), yaw: 45.0, size: (0.1, 0.1, 0.1), \
         entity: Some(Entity(\"camera.door\"))),\n                Object(id: \"sofa\"",
    )
}

/// The picture size `client` gets for `id` (`(0, 0)`: none).
fn ask(client: &mut MockHubClient, id: &str) -> (u16, u16) {
    let entity = EntityRef::new(SourceId(0), id);
    client
        .send(&ClientMsg::GetCameraSnapshot {
            entity: entity.clone(),
        })
        .unwrap();
    let got = client
        .recv_until(|m| matches!(m, ServerMsg::CameraSnapshot { entity: e, .. } if *e == entity))
        .unwrap();
    let ServerMsg::CameraSnapshot { size, .. } = got else {
        unreachable!()
    };
    size
}

#[test]
fn a_viewer_sees_only_cameras_placed_in_the_house() {
    let mock = MockHa::start(Scenario {
        entities: vec![
            MockEntity::new(PLACED, "idle"),
            MockEntity::new(UNPLACED, "idle"),
        ],
        ..Scenario::default()
    });
    mock.serve_http(
        "/api/camera_proxy/camera.door",
        "image/jpeg",
        jpeg(64, 48),
        0,
    );
    mock.serve_http(
        "/api/camera_proxy/camera.bedroom",
        "image/jpeg",
        jpeg(32, 24),
        0,
    );
    let mut hub = support::start(&mock, false);
    std::fs::write(&hub.house_file, house_with_camera()).unwrap();
    hub.restart();

    let mut viewer = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    viewer
        .recv_until(|m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()))
        .unwrap();
    assert_eq!(ask(&mut viewer, PLACED), (64, 48), "placed: shown");
    assert_eq!(ask(&mut viewer, UNPLACED), (0, 0), "not placed: hidden");

    let mut admin = MockHubClient::connect_hello(&hub.url, Some(&hub.admin.token)).unwrap();
    admin
        .recv_until(|m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()))
        .unwrap();
    assert_eq!(
        ask(&mut admin, UNPLACED),
        (32, 24),
        "an admin sees every camera"
    );
    let fetched = mock
        .http_requests()
        .iter()
        .filter(|(path, _)| path.contains("camera.bedroom"))
        .count();
    assert_eq!(fetched, 1, "the viewer's request never reached HA");
}
