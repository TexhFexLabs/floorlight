//! Media artwork on the core host (P4.2.1): URL rules, the HA token, scaling, caching and
//! the I/O loop never waiting on a fetch.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::artwork::{ARTWORK_PX, Artwork, ArtworkTrust, NEGATIVE_TTL_MS, fetch};
use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{Core, HaEvents, IN_PROC_CAPACITY, Waker, in_proc_pair, toggle};
use floorlight_ha::Token;
use floorlight_hub::fanout::SessionId;
use floorlight_protocol::{
    AttrValue, ClientMsg, EntityDiff, EntityRef, EntityState, PROTOCOL_VERSION, ServerMsg, SourceId,
};
use floorlight_testkit::{MockEntity, MockHa, Scenario};
use serde_json::json;
use support::test_pki;

const TV: &str = "media_player.tv";
const PROXY: &str = "/api/media_player_proxy/media_player.tv?token=abc";

fn tv() -> EntityRef {
    EntityRef::new(SourceId(0), TV)
}

/// A core that knows the TV with `picture` as its `entity_picture`.
fn core_with(picture: &str) -> Core {
    let mut core = Core::new();
    let state = EntityState {
        state: "playing".into(),
        attributes: vec![("entity_picture".into(), AttrValue::Str(picture.into()))],
        last_changed: 0.0,
        last_updated: 0.0,
    };
    core.on_ha(
        HaEvents {
            diffs: &[EntityDiff::Add { id: tv(), state }],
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

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([30, 30, 200]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn s(n: u32) -> SessionId {
    SessionId(n)
}

/// Runs every queued job synchronously and feeds the results back.
fn run_jobs(art: &mut Artwork, now_ms: u64) -> Vec<(SessionId, ServerMsg)> {
    let mut out = Vec::new();
    for job in art.take_jobs() {
        let r = fetch(&job);
        out.extend(art.on_fetched(job.key, r, now_ms));
    }
    out
}

fn image_of(msg: &ServerMsg) -> (&(u16, u16), &[u8]) {
    match msg {
        ServerMsg::Artwork { size, rgba, .. } => (size, rgba),
        other => panic!("not artwork: {other:?}"),
    }
}

#[test]
fn relative_picture_uses_the_token_and_is_scaled() {
    let mock = MockHa::start(Scenario::default());
    mock.serve_http(PROXY, "image/png", png(600, 300), 0);
    let core = core_with(PROXY);
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    assert_eq!(
        art.request(s(1), &tv(), &core, 0),
        None,
        "fetched in the background"
    );
    let replies = run_jobs(&mut art, 10);
    assert_eq!(replies.len(), 1);
    let (size, rgba) = image_of(&replies[0].1);
    assert_eq!(*size, (ARTWORK_PX as u16, ARTWORK_PX as u16));
    assert_eq!(rgba.len(), (ARTWORK_PX * ARTWORK_PX * 4) as usize);
    // 600 × 300 → 256 × 128, letterboxed: transparent rows above, opaque in the middle
    let alpha = |x: u32, y: u32| rgba[((y * ARTWORK_PX + x) * 4 + 3) as usize];
    assert_eq!(alpha(128, 10), 0);
    assert_eq!(alpha(128, 128), 255);
    assert_eq!(alpha(128, 250), 0);
    let reqs = mock.http_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].0, PROXY);
    assert_eq!(reqs[0].1.as_deref(), Some("Bearer mock-token"));
    // a cache hit answers at once
    assert!(matches!(
        art.request(s(1), &tv(), &core, 20),
        Some(ServerMsg::Artwork { ref rgba, .. }) if !rgba.is_empty()
    ));
    assert!(art.take_jobs().is_empty());
}

#[test]
fn jpeg_is_decoded_too() {
    let mock = MockHa::start(Scenario::default());
    mock.serve_http(PROXY, "image/jpeg", jpeg(100, 100), 0);
    let core = core_with(PROXY);
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    art.request(s(1), &tv(), &core, 0);
    let replies = run_jobs(&mut art, 10);
    let (_, rgba) = image_of(&replies[0].1);
    assert!(!rgba.is_empty());
}

#[test]
fn absolute_picture_is_fetched_without_token() {
    let dir = std::env::temp_dir().join(format!("floorlight-art-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (ca, cert, key) = test_pki(&dir);
    let mock = MockHa::start_tls(Scenario::default(), &cert, &key);
    mock.serve_http("/art.png", "image/png", png(64, 64), 0);
    let picture = format!("{}/art.png", mock.http_base());
    assert!(picture.starts_with("https://localhost:"), "{picture}");
    let core = core_with(&picture);
    let trust = ArtworkTrust {
        absolute_ca_pem: Some(std::fs::read(ca).unwrap()),
        ..ArtworkTrust::default()
    };
    // HA itself is elsewhere: the absolute URL must not carry its token
    let mut art = Artwork::new(
        "ws://127.0.0.1:9/api/websocket",
        Token::new("secret"),
        trust,
    );
    art.request(s(1), &tv(), &core, 0);
    let replies = run_jobs(&mut art, 10);
    assert!(!image_of(&replies[0].1).1.is_empty(), "fetched");
    let reqs = mock.http_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].1, None, "no Authorization header");
}

#[test]
fn foreign_scheme_is_refused() {
    let mock = MockHa::start(Scenario::default());
    for picture in [
        "http://192.0.2.1/x.png",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "//evil.example/x.png",
        "",
    ] {
        let core = core_with(picture);
        let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
        let reply = art.request(s(1), &tv(), &core, 0);
        assert!(
            matches!(&reply, Some(ServerMsg::Artwork { rgba, .. }) if rgba.is_empty()),
            "{picture:?}: {reply:?}"
        );
        assert!(art.take_jobs().is_empty(), "{picture:?}");
    }
    assert!(mock.http_requests().is_empty(), "nothing was sent");
}

#[test]
fn bad_body_is_empty_and_cached() {
    let mock = MockHa::start(Scenario::default());
    let mut truncated = png(64, 64);
    truncated.truncate(truncated.len() / 2);
    mock.serve_http(PROXY, "image/png", truncated, 0);
    let big = "/api/media_player_proxy/big";
    mock.serve_http(big, "image/png", vec![0u8; 5 << 20], 0);
    for (path, name) in [(PROXY, "truncated"), (big, "5 MiB")] {
        let core = core_with(path);
        let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
        art.request(s(1), &tv(), &core, 0);
        let replies = run_jobs(&mut art, 1_000);
        assert!(image_of(&replies[0].1).1.is_empty(), "{name}");
        // within 60 s: answered from the negative cache, no fetch
        let again = art.request(s(2), &tv(), &core, 1_000 + NEGATIVE_TTL_MS - 1);
        assert!(matches!(again, Some(ServerMsg::Artwork { ref rgba, .. }) if rgba.is_empty()));
        assert!(art.take_jobs().is_empty(), "{name}");
        // after it: tried again
        assert_eq!(
            art.request(s(2), &tv(), &core, 1_000 + NEGATIVE_TTL_MS + 1),
            None
        );
        assert_eq!(art.take_jobs().len(), 1, "{name}");
    }
}

#[test]
fn two_sessions_share_one_fetch() {
    let mock = MockHa::start(Scenario::default());
    mock.serve_http(PROXY, "image/png", png(32, 32), 0);
    let core = core_with(PROXY);
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    assert_eq!(art.request(s(1), &tv(), &core, 0), None);
    assert_eq!(art.request(s(2), &tv(), &core, 0), None);
    let replies = run_jobs(&mut art, 10);
    let mut to: Vec<u32> = replies.iter().map(|(s, _)| s.0).collect();
    to.sort_unstable();
    assert_eq!(to, [1, 2]);
    assert_eq!(mock.http_requests().len(), 1);
}

#[test]
fn at_most_two_fetches_run_at_once() {
    let mock = MockHa::start(Scenario::default());
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    for i in 0..4 {
        let core = core_with(&format!("/api/media_player_proxy/p{i}"));
        art.request(s(1), &tv(), &core, 0);
    }
    let first = art.take_jobs();
    assert_eq!(first.len(), 2);
    assert!(art.take_jobs().is_empty(), "two still running");
    art.on_fetched(first[0].key, Err("x".into()), 0);
    assert_eq!(art.take_jobs().len(), 1);
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

/// Review focus 3: the I/O loop answers a command while a slow artwork fetch runs.
#[test]
fn fetch_does_not_block_the_loop() {
    let picture = PROXY;
    let mock = MockHa::start(Scenario {
        entities: vec![
            MockEntity::new("light.demo", "off"),
            MockEntity::new(TV, "playing").with_attr("entity_picture", json!(picture)),
        ],
        ..Scenario::default()
    });
    mock.serve_http(picture, "image/png", png(16, 16), 3_000);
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
    let mut replica = floorlight_core::Replica::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while replica.view(&tv()).is_none() && Instant::now() < deadline {
        while let Some(m) = client.try_recv() {
            replica.apply(&m, 0);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    client.send(ClientMsg::GetArtwork { entity: tv() }).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let light = EntityRef::new(SourceId(0), "light.demo");
    let cmd = toggle(&replica, &light).expect("a toggle");
    let msg = replica.command(cmd, 0);
    let sent = Instant::now();
    client.send(msg).unwrap();
    let mut result_at = None;
    let mut artwork_at = None;
    let deadline = Instant::now() + Duration::from_secs(6);
    while (result_at.is_none() || artwork_at.is_none()) && Instant::now() < deadline {
        match client.try_recv() {
            Some(ServerMsg::CommandResult { .. }) => result_at = Some(sent.elapsed()),
            Some(ServerMsg::Artwork { rgba, .. }) => {
                assert!(!rgba.is_empty());
                artwork_at = Some(sent.elapsed());
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let result_at = result_at.expect("a command result");
    assert!(result_at < Duration::from_millis(200), "{result_at:?}");
    assert!(artwork_at.expect("the artwork, later") > result_at);
}

/// Review I1: a small body that declares a huge image is refused from its header, before
/// the decoder allocates the pixels.
#[test]
fn oversize_dimensions_are_refused_before_decoding() {
    use floorlight_app::artwork::{MAX_DECODE_PX, decode};
    assert!(decode(&png(MAX_DECODE_PX, 1)).is_ok(), "at the limit");
    let wide = decode(&png(MAX_DECODE_PX + 1, 1)).unwrap_err();
    assert!(wide.contains("too large"), "{wide}");
    let tall = decode(&png(1, MAX_DECODE_PX + 1)).unwrap_err();
    assert!(tall.contains("too large"), "{tall}");
    // and through a real fetch: empty reply, negative cache
    let mock = MockHa::start(Scenario::default());
    mock.serve_http(PROXY, "image/png", png(1, MAX_DECODE_PX + 1), 0);
    let core = core_with(PROXY);
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    art.request(s(1), &tv(), &core, 0);
    let replies = run_jobs(&mut art, 10);
    assert!(image_of(&replies[0].1).1.is_empty());
    assert!(matches!(
        art.request(s(1), &tv(), &core, 20),
        Some(ServerMsg::Artwork { ref rgba, .. }) if rgba.is_empty()
    ));
}

/// Review I4: only media players have artwork; a camera snapshot is never fetched for a
/// client, whatever its role.
#[test]
fn non_media_entities_get_no_artwork() {
    let mock = MockHa::start(Scenario::default());
    let cam_url = "/api/camera_proxy/camera.door?token=abc";
    mock.serve_http(cam_url, "image/png", png(32, 32), 0);
    let mut core = Core::new();
    let cam = EntityRef::new(SourceId(0), "camera.door");
    let state = EntityState {
        state: "idle".into(),
        attributes: vec![("entity_picture".into(), AttrValue::Str(cam_url.into()))],
        last_changed: 0.0,
        last_updated: 0.0,
    };
    core.on_ha(
        HaEvents {
            diffs: &[EntityDiff::Add {
                id: cam.clone(),
                state,
            }],
            snapshot_complete: true,
            results: &[],
            state: None,
            events: &[],
            location: None,
        },
        &mut Vec::new(),
    );
    let mut art = Artwork::new(&mock.url, Token::new("mock-token"), ArtworkTrust::default());
    let reply = art.request(s(1), &cam, &core, 0);
    assert!(matches!(reply, Some(ServerMsg::Artwork { ref rgba, .. }) if rgba.is_empty()));
    assert!(art.take_jobs().is_empty());
    assert!(mock.http_requests().is_empty(), "nothing was fetched");
}
