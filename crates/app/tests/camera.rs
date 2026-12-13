//! Camera snapshots on the core host (1.3, protocol 6, ADR 0068): fetched through HA's
//! camera proxy with the token, fitted into 1024 px, shared between sessions for 10 s,
//! never for other domains, and answered through the I/O loop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::camera::{Cameras, FRESH_MS, fetch};
use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{Core, HaEvents, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_hub::fanout::SessionId;
use floorlight_protocol::{
    ClientMsg, EntityDiff, EntityRef, EntityState, PROTOCOL_VERSION, ServerMsg, SourceId,
};
use floorlight_testkit::{MockEntity, MockHa, Scenario};

const DOOR: &str = "camera.door";
const PROXY: &str = "/api/camera_proxy/camera.door";

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn core_with(ids: &[&str]) -> Core {
    let mut core = Core::new();
    let diffs: Vec<EntityDiff> = ids
        .iter()
        .map(|id| EntityDiff::Add {
            id: r(id),
            state: EntityState {
                state: "idle".into(),
                attributes: vec![],
                last_changed: 0.0,
                last_updated: 0.0,
            },
        })
        .collect();
    core.on_ha(
        HaEvents {
            diffs: &diffs,
            snapshot_complete: true,
            results: &[],
            state: None,
            events: &[],
            location: None,
        },
        &mut Vec::new(),
    );
    core
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([30, 90, 200]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn run_jobs(c: &mut Cameras, now_ms: u64) -> Vec<(SessionId, ServerMsg)> {
    let mut out = Vec::new();
    for job in c.take_jobs() {
        let res = fetch(&job, 1_800_000_000_000);
        out.extend(c.on_fetched(&job.entity, res, now_ms));
    }
    out
}

fn picture(msg: &ServerMsg) -> ((u16, u16), usize) {
    match msg {
        ServerMsg::CameraSnapshot { size, rgb, .. } => (*size, rgb.len()),
        other => panic!("not a snapshot: {other:?}"),
    }
}

#[test]
fn snapshot_uses_the_token_and_is_fitted() {
    let mock = MockHa::start(Scenario::default());
    mock.serve_http(PROXY, "image/jpeg", jpeg(1920, 1080), 0);
    let core = core_with(&[DOOR]);
    let mut cams = Cameras::new(&mock.url, Token::new("mock-token"), None);
    assert_eq!(cams.request(SessionId(1), &r(DOOR), &core, 0), None);
    // a second session asking meanwhile shares the fetch
    assert_eq!(cams.request(SessionId(2), &r(DOOR), &core, 5), None);
    let replies = run_jobs(&mut cams, 10);
    assert_eq!(replies.len(), 2);
    assert_eq!(picture(&replies[0].1), ((1024, 576), 1024 * 576 * 3));
    let reqs = mock.http_requests();
    assert_eq!(reqs.len(), 1, "one HA call for two sessions");
    assert_eq!(reqs[0].0, PROXY);
    assert_eq!(reqs[0].1.as_deref(), Some("Bearer mock-token"));
    // within 10 s the cached picture answers at once; after that HA is asked again
    assert!(
        cams.request(SessionId(3), &r(DOOR), &core, 10 + FRESH_MS - 1)
            .is_some()
    );
    assert!(
        cams.request(SessionId(3), &r(DOOR), &core, 10 + FRESH_MS)
            .is_none()
    );
}

#[test]
fn other_domains_and_unknown_cameras_are_refused_without_a_request() {
    let mock = MockHa::start(Scenario::default());
    let core = core_with(&[DOOR, "media_player.tv"]);
    let mut cams = Cameras::new(&mock.url, Token::new("mock-token"), None);
    for id in ["media_player.tv", "camera.unknown", "person.alex"] {
        let reply = cams
            .request(SessionId(1), &r(id), &core, 0)
            .expect("answered at once");
        assert_eq!(picture(&reply), ((0, 0), 0), "{id}");
    }
    assert!(cams.take_jobs().is_empty());
    assert!(mock.http_requests().is_empty());
}

#[test]
fn a_failed_camera_answers_empty_and_waits_before_trying_again() {
    let mock = MockHa::start(Scenario::default());
    let core = core_with(&[DOOR]);
    let mut cams = Cameras::new(&mock.url, Token::new("mock-token"), None);
    assert!(cams.request(SessionId(1), &r(DOOR), &core, 0).is_none());
    let replies = run_jobs(&mut cams, 10);
    assert_eq!(picture(&replies[0].1), ((0, 0), 0), "404 from HA");
    assert!(
        cams.request(SessionId(1), &r(DOOR), &core, 20).is_some(),
        "remembered"
    );
    assert!(cams.take_jobs().is_empty());
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

/// End to end through the I/O loop: a client asks, the core host answers.
#[test]
fn the_io_loop_answers_a_snapshot_request() {
    let mock = MockHa::start(Scenario {
        entities: vec![MockEntity::new(DOOR, "idle")],
        ..Scenario::default()
    });
    mock.serve_http(PROXY, "image/jpeg", jpeg(640, 480), 0);
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _io = IoThread::spawn(
        IoConfig {
            ha_url: mock.url.clone(),
            token: Token::new("mock-token"),
            ca_file: None,
            refresh: None,
        },
        server,
        wake,
    )
    .expect("io thread");
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut asked = false;
    let mut got = None;
    while Instant::now() < deadline && got.is_none() {
        match client.try_recv() {
            Some(ServerMsg::Snapshot { entities }) if !entities.is_empty() && !asked => {
                client
                    .send(ClientMsg::GetCameraSnapshot { entity: r(DOOR) })
                    .unwrap();
                asked = true;
            }
            Some(m @ ServerMsg::CameraSnapshot { .. }) => got = Some(m),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let msg = got.expect("a snapshot");
    assert_eq!(picture(&msg), ((640, 480), 640 * 480 * 3));
    let ServerMsg::CameraSnapshot { taken_ms, .. } = msg else {
        unreachable!()
    };
    assert!(taken_ms > 1_700_000_000_000, "stamped with the wall clock");
}
