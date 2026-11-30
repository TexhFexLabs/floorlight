//! The HydroNode station profile against the synthetic SPEC §16 fixture, through the mock
//! HA, the I/O thread and the client state (P4.3.2).

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Replica, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_house::{Entity, StationBinding};
use floorlight_protocol::{
    AttrValue, ClientMsg, EntityRef, EntityState, PROTOCOL_VERSION, ServerMsg, SourceId,
};
use floorlight_render::OrbitCamera;
use floorlight_testkit::MockHaHandle;
use floorlight_testkit::fixtures::hydronode;
use floorlight_ui::app::state::AppState;
use floorlight_ui::profiles::Severity;
use floorlight_ui::profiles::hydronode::{accent, badge, band_colour, panel_lines};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn binding(scenario_ids: &[String]) -> StationBinding {
    StationBinding {
        device: Some("garden-device".into()),
        entities: scenario_ids
            .iter()
            .map(|e| Entity(e.as_str().into()))
            .collect(),
        shown: vec![Entity("sensor.garden_bme_temperature".into())],
        profile: None,
    }
}

struct Rig {
    _mock: MockHaHandle,
    _io: IoThread,
    client: ClientEnd,
    state: AppState,
    binding: StationBinding,
    events: Vec<(String, serde_json::Value)>,
}

fn rig() -> Rig {
    let (scenario, events) = hydronode("synthetic");
    let ids: Vec<String> = scenario
        .entities
        .iter()
        .map(|e| e.entity_id.clone())
        .collect();
    let mock = floorlight_testkit::MockHa::start(scenario);
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let io = IoThread::spawn(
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
    let mut state = AppState::new(OrbitCamera::framing(floorlight_render::Aabb {
        min: glam::Vec3::ZERO,
        max: glam::Vec3::ONE,
    }));
    let deadline = Instant::now() + Duration::from_secs(5);
    let probe = EntityRef::new(SourceId(0), "sensor.garden_incidents_open");
    while state.replica.view(&probe).is_none() && Instant::now() < deadline {
        state.on_server_msgs(&client, 0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        state.replica.view(&probe).is_some(),
        "fixture states arrived"
    );
    Rig {
        _mock: mock,
        _io: io,
        client,
        state,
        binding: binding(&ids),
        events,
    }
}

#[test]
fn badge_shows_count_and_highest_severity() {
    let r = rig();
    let b = badge(&r.state.replica, &r.binding).expect("a badge");
    assert_eq!((b.count, b.severity), (1, Severity::High));
}

#[test]
fn aqi_band_sets_the_accent() {
    let r = rig();
    assert_eq!(accent(&r.state.replica, &r.binding), band_colour("good"));
    assert!(band_colour("good").is_some());
}

#[test]
fn panel_lists_summary_findings_and_recommendations() {
    let r = rig();
    let lines = panel_lines(&r.state.replica, &r.binding);
    let all = lines.join("\n");
    assert!(all.contains("Air is fine, soil is drying out."), "{all}");
    assert!(
        all.contains("• Soil moisture fell below 35 % overnight."),
        "{all}"
    );
    assert!(all.contains("→ Water the bed this evening."), "{all}");
    assert!(all.contains("dry_soil") && all.contains("high"), "{all}");
}

#[test]
fn live_event_reaches_the_panel_in_the_next_frame() {
    let mut r = rig();
    let (ty, data) = r.events[0].clone();
    r._mock.fire_event(&ty, data);
    // other messages may arrive first and ask for frames too: wait for the batch that
    // carries the event, and check that this batch asks for a frame
    let deadline = Instant::now() + Duration::from_secs(3);
    let live = |r: &Rig| {
        panel_lines(&r.state.replica, &r.binding)
            .first()
            .is_some_and(|l| l.starts_with("● live"))
    };
    let mut redraw_with_event = false;
    while !live(&r) && Instant::now() < deadline {
        let redraw = r.state.on_server_msgs(&r.client, 0);
        redraw_with_event = redraw && live(&r);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(redraw_with_event, "the event asks for a frame");
    let lines = panel_lines(&r.state.replica, &r.binding);
    assert!(
        lines[0].starts_with("● live hydronode_analysis"),
        "{lines:?}"
    );
    assert!(lines[0].contains("Soil is dry."), "{lines:?}");
}

#[test]
fn unknown_severity_and_band_are_neutral() {
    let mut rep = Replica::new();
    let st = |state: &str, attrs: Vec<(&str, AttrValue)>| EntityState {
        state: state.into(),
        attributes: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        last_changed: 0.0,
        last_updated: 0.0,
    };
    let incident = AttrValue::Map(vec![(
        "severity".into(),
        AttrValue::Str("apocalyptic".into()),
    )]);
    rep.apply(
        &ServerMsg::Snapshot {
            entities: vec![
                (
                    EntityRef::new(SourceId(0), "sensor.x_incidents_open"),
                    st("1", vec![("incidents", AttrValue::List(vec![incident]))]),
                ),
                (
                    EntityRef::new(SourceId(0), "sensor.x_air_quality_index"),
                    st("50", vec![("band", AttrValue::Str("purple_rain".into()))]),
                ),
            ],
        },
        0,
    );
    let b = binding(&[
        "sensor.x_incidents_open".to_owned(),
        "sensor.x_air_quality_index".to_owned(),
    ]);
    assert_eq!(badge(&rep, &b).unwrap().severity, Severity::None);
    assert_eq!(accent(&rep, &b), None);
}
