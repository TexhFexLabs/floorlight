//! The 24 h history on the core host: recorder backfill through the mock HA, `GetHistory`
//! and the client mirror (P4.4.2).

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use floorlight_app::house_host::HouseHost;
use floorlight_app::io_thread::{IoConfig, IoParts, IoThread, IoWake};
use floorlight_core::history::{Bucket, MINUTES};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, in_proc_pair};
use floorlight_ha::Token;
use floorlight_house::Entity;
use floorlight_house::model::{RoomClimate, from_ron_str};
use floorlight_protocol::{ClientMsg, EntityRef, PROTOCOL_VERSION, SourceId};
use floorlight_render::OrbitCamera;
use floorlight_testkit::{Faults, MockEntity, MockHa, MockHaHandle, Scenario};
use floorlight_ui::app::state::AppState;
use support::{MINIMAL, NoWake};

const SENSORS: [&str; 3] = ["sensor.t", "sensor.h", "sensor.co2"];
/// Canned points cover minutes `now − 1 … now − SPAN` (leaves room for a minute boundary
/// during the test).
const SPAN: u32 = 1_400;

fn eref(e: &str) -> EntityRef {
    EntityRef::new(SourceId(0), e)
}

fn now_minute() -> u32 {
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    u32::try_from(s / 60).unwrap()
}

/// The canned value of sensor `i` in minute `m`.
fn canned(i: usize, m: u32) -> f32 {
    (i * 100) as f32 + (m % 7) as f32
}

struct Rig {
    mock: MockHaHandle,
    _io: IoThread,
    client: ClientEnd,
    state: AppState,
    base: u32,
    _dir: std::path::PathBuf,
}

fn rig(name: &str, faults: Faults) -> Rig {
    let base = now_minute();
    let history = SENSORS
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let pts = (1..=SPAN)
                .rev()
                .map(|k| {
                    let m = base - k;
                    (f64::from(m) * 60.0 + 30.0, canned(i, m).to_string())
                })
                .collect();
            ((*e).to_owned(), pts)
        })
        .collect();
    let mock = MockHa::start(Scenario {
        entities: vec![
            MockEntity::new("sensor.t", "21.5"),
            MockEntity::new("sensor.h", "48"),
            MockEntity::new("sensor.co2", "650"),
        ],
        faults,
        history,
        ..Scenario::default()
    });

    let dir = std::env::temp_dir().join(format!("fl-history-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut house = from_ron_str(MINIMAL).unwrap();
    house.floors[0].rooms[0].climate = Some(RoomClimate {
        temperature: Some(Entity("sensor.t".into())),
        humidity: Some(Entity("sensor.h".into())),
        co2: Some(Entity("sensor.co2".into())),
        values: Vec::new(),
    });
    let host = HouseHost::with_house(&dir.join("home.ron"), &dir.join("backups"), house);

    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let io = IoThread::spawn_with(
        IoConfig {
            ha_url: mock.url.clone(),
            token: Token::new("mock-token"),
            ca_file: None,
            refresh: None,
        },
        IoParts {
            local: Some(server),
            hub: None,
            house: Some(host),
            settings: None,
            demo: None,
        },
        wake,
    )
    .expect("io thread");
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let mut state = AppState::new(OrbitCamera::framing(floorlight_render::Aabb {
        min: glam::Vec3::ZERO,
        max: glam::Vec3::ONE,
    }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while state.replica.view(&eref("sensor.t")).is_none() && Instant::now() < deadline {
        state.on_server_msgs(&client, 0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        state.replica.view(&eref("sensor.t")).is_some(),
        "states arrived"
    );
    Rig {
        mock,
        _io: io,
        client,
        state,
        base,
        _dir: dir,
    }
}

/// The client's mirrored buckets of `e`: (end minute, oldest → newest).
fn mirrored(r: &Rig, e: &str) -> Option<(u32, Vec<Bucket>)> {
    let h = r.state.replica.history();
    let s = h.series(&eref(e))?;
    let (end, it) = h.buckets(s);
    Some((end, it.collect()))
}

fn filled(b: &[Bucket]) -> usize {
    b.iter().filter(|b| !b.avg.is_nan()).count()
}

/// Asks for the history until `done` holds (the backfill runs in the background).
fn fetch_until(r: &mut Rig, done: impl Fn(&Rig) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        r.client
            .send(ClientMsg::GetHistory {
                entities: SENSORS.iter().map(|e| eref(e)).collect(),
            })
            .unwrap();
        let until = Instant::now() + Duration::from_millis(100);
        while Instant::now() < until {
            r.state.on_server_msgs(&r.client, 0);
            std::thread::sleep(Duration::from_millis(5));
        }
        if done(r) {
            return true;
        }
    }
    false
}

fn wait_for(cond: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn start_backfills_bound_series() {
    let mut r = rig("start", Faults::default());
    let ok = fetch_until(&mut r, |r| {
        SENSORS
            .iter()
            .all(|e| mirrored(r, e).is_some_and(|(_, b)| filled(&b) >= SPAN as usize))
    });
    assert!(ok, "the backfill reached the client");
    let requests = r.mock.history_requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    for (i, e) in SENSORS.iter().enumerate() {
        let (end, b) = mirrored(&r, e).unwrap();
        assert_eq!(b.len(), MINUTES);
        for k in [1, 2, 60, 700, SPAN] {
            let m = r.base - k;
            let idx = MINUTES - 1 - (end - m) as usize;
            let want = canned(i, m);
            assert_eq!(b[idx].avg, want, "{e} minute -{k}");
            assert_eq!((b[idx].min, b[idx].max), (want, want), "{e} minute -{k}");
        }
    }
}

#[test]
fn reconnect_backfills_again() {
    let mut r = rig("reconnect", Faults::default());
    let mock = &r.mock;
    assert!(wait_for(|| mock.history_requests().len() == 1));
    r.mock.kick_clients();
    let mock = &r.mock;
    assert!(
        wait_for(|| mock.history_requests().len() >= 2),
        "a second history_during_period after the reconnect"
    );
    // the client still gets full buffers afterwards
    assert!(fetch_until(&mut r, |r| {
        mirrored(r, "sensor.t").is_some_and(|(_, b)| filled(&b) >= SPAN as usize)
    }));
}

#[test]
fn history_error_leaves_empty_buffers() {
    let mut r = rig(
        "error",
        Faults {
            history_error: true,
            ..Faults::default()
        },
    );
    let mock = &r.mock;
    assert!(wait_for(|| !mock.history_requests().is_empty()));
    assert!(fetch_until(&mut r, |r| mirrored(r, "sensor.t").is_some()));
    let (_, b) = mirrored(&r, "sensor.t").unwrap();
    assert!(filled(&b) <= 2, "only live values, got {}", filled(&b));
    // the app keeps running: entities still update
    r.mock.set_state("sensor.t", "23.0");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while !seen && Instant::now() < deadline {
        r.state.on_server_msgs(&r.client, 0);
        seen = r
            .state
            .replica
            .view(&eref("sensor.t"))
            .is_some_and(|v| &*v.state == "23.0");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(seen, "live entity updates continue");
}

#[test]
fn live_values_continue_on_the_client() {
    let mut r = rig("live", Faults::default());
    assert!(fetch_until(&mut r, |r| {
        mirrored(r, "sensor.t").is_some_and(|(_, b)| filled(&b) >= SPAN as usize)
    }));
    r.mock.set_state("sensor.t", "99.5");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while !seen && Instant::now() < deadline {
        r.state.on_server_msgs(&r.client, 0);
        seen =
            mirrored(&r, "sensor.t").is_some_and(|(_, b)| b.last().is_some_and(|x| x.max == 99.5));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        seen,
        "the mirror recorded the live change into its newest bucket"
    );
}
