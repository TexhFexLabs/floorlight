//! Uptime Kuma status page parsing (P7.5.3): recorded bodies of
//! `/api/status-page/<slug>` and `/api/status-page/heartbeat/<slug>` become
//! `binary_sensor.kuma_<monitor>` connectivity entities.

use floorlight_protocol::{AttrValue, EntityDiff, EntityRef, EntityState, SourceId, attr};
use floorlight_sources::uptime_kuma::parse_status;
use floorlight_sources::{MAX_BODY_BYTES, SourceError};

const SRC: SourceId = SourceId(4);
const NOW: f64 = 1_764_496_800.0;
const PAGE: &str = include_str!("fixtures/uptime_kuma/page.json");
const BEATS: &str = include_str!("fixtures/uptime_kuma/heartbeat.json");

fn added(d: &EntityDiff) -> (&EntityRef, &EntityState) {
    match d {
        EntityDiff::Add { id, state } => (id, state),
        other => panic!("expected Add, got {other:?}"),
    }
}

fn str_attr<'a>(s: &'a EntityState, key: &str) -> Option<&'a str> {
    match attr(&s.attributes, key)? {
        AttrValue::Str(v) => Some(v),
        _ => None,
    }
}

fn num_attr(s: &EntityState, key: &str) -> Option<f64> {
    match attr(&s.attributes, key)? {
        AttrValue::Num(v) => Some(*v),
        _ => None,
    }
}

fn find<'a>(diffs: &'a [EntityDiff], id: &str) -> &'a EntityState {
    let d = diffs
        .iter()
        .find(|d| d.id().id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} missing"));
    added(d).1
}

#[test]
fn one_entity_per_monitor_sorted_and_deduplicated() {
    let diffs = parse_status(SRC, PAGE, BEATS, NOW).unwrap();
    let ids: Vec<&str> = diffs.iter().map(|d| d.id().id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "binary_sensor.kuma_backup_job",
            "binary_sensor.kuma_home_assistant",
            "binary_sensor.kuma_nas_smb",
            "binary_sensor.kuma_router",
            "binary_sensor.kuma_zigbee2mqtt"
        ],
        "Home Assistant is in two groups but appears once"
    );
    assert!(diffs.iter().all(|d| d.id().source == SRC));
}

#[test]
fn up_monitor_is_on_with_latest_latency() {
    let diffs = parse_status(SRC, PAGE, BEATS, NOW).unwrap();
    let ha = find(&diffs, "binary_sensor.kuma_home_assistant");
    assert_eq!(&*ha.state, "on");
    assert_eq!(num_attr(ha, "latency_ms"), Some(38.0));
    assert_eq!(str_attr(ha, "status"), Some("up"));
    assert_eq!(str_attr(ha, "device_class"), Some("connectivity"));
    assert_eq!(str_attr(ha, "friendly_name"), Some("Home Assistant"));
    assert_eq!(num_attr(ha, "uptime_24h"), Some(99.86));
    assert_eq!(ha.last_updated, NOW);
    assert!(ha.attributes.windows(2).all(|w| w[0].0 < w[1].0));
}

#[test]
fn down_monitor_is_off_without_latency() {
    let diffs = parse_status(SRC, PAGE, BEATS, NOW).unwrap();
    let z = find(&diffs, "binary_sensor.kuma_zigbee2mqtt");
    assert_eq!(&*z.state, "off");
    assert_eq!(str_attr(z, "status"), Some("down"));
    assert_eq!(num_attr(z, "latency_ms"), None);
}

#[test]
fn monitor_without_beats_is_unavailable() {
    let diffs = parse_status(SRC, PAGE, BEATS, NOW).unwrap();
    let nas = find(&diffs, "binary_sensor.kuma_nas_smb");
    assert_eq!(&*nas.state, "unavailable");
    assert_eq!(str_attr(nas, "status"), Some("no data"));
}

#[test]
fn pending_and_maintenance_are_unknown() {
    let diffs = parse_status(SRC, PAGE, BEATS, NOW).unwrap();
    let backup = find(&diffs, "binary_sensor.kuma_backup_job");
    assert_eq!(&*backup.state, "unknown");
    assert_eq!(str_attr(backup, "status"), Some("pending"));
    let router = find(&diffs, "binary_sensor.kuma_router");
    assert_eq!(&*router.state, "unknown");
    assert_eq!(str_attr(router, "status"), Some("maintenance"));
    assert_eq!(num_attr(router, "latency_ms"), Some(2.0));
}

#[test]
fn heartbeats_missing_entirely_make_everything_unavailable() {
    let beats = include_str!("fixtures/uptime_kuma/heartbeat_empty.json");
    let diffs = parse_status(SRC, PAGE, beats, NOW).unwrap();
    assert_eq!(diffs.len(), 5);
    assert!(diffs.iter().all(|d| &*added(d).1.state == "unavailable"));
}

#[test]
fn empty_page() {
    let page = include_str!("fixtures/uptime_kuma/page_empty.json");
    let beats = include_str!("fixtures/uptime_kuma/heartbeat_empty.json");
    assert_eq!(parse_status(SRC, page, beats, NOW).unwrap(), vec![]);
}

#[test]
fn not_found_is_an_api_error() {
    let nf = include_str!("fixtures/uptime_kuma/not_found.json");
    match parse_status(SRC, nf, BEATS, NOW) {
        Err(SourceError::Api(m)) => assert!(m.contains("Not Found"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        parse_status(SRC, PAGE, nf, NOW),
        Err(SourceError::Api(_))
    ));
}

#[test]
fn wrong_shape_is_a_json_error() {
    assert!(matches!(
        parse_status(SRC, "{}", BEATS, NOW),
        Err(SourceError::Json(_))
    ));
    assert!(matches!(
        parse_status(SRC, PAGE, "[]", NOW),
        Err(SourceError::Json(_))
    ));
    assert!(matches!(
        parse_status(SRC, "<html>", BEATS, NOW),
        Err(SourceError::Json(_))
    ));
}

#[test]
fn too_large_body_is_refused() {
    let big = " ".repeat(MAX_BODY_BYTES + 1);
    assert_eq!(
        parse_status(SRC, &big, BEATS, NOW),
        Err(SourceError::TooLarge)
    );
    assert_eq!(
        parse_status(SRC, PAGE, &big, NOW),
        Err(SourceError::TooLarge)
    );
}
