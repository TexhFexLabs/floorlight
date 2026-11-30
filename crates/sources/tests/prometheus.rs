//! Prometheus response parsing (P7.5.1): recorded HTTP API bodies become synthetic
//! entities and backfill points.

use floorlight_core::history::HistoryStore;
use floorlight_protocol::{AttrValue, EntityDiff, EntityRef, EntityState, SourceId, attr};
use floorlight_sources::prometheus::{
    PromQuery, instant_url, parse_instant, parse_range, range_url,
};
use floorlight_sources::{MAX_BODY_BYTES, SourceError};

const SRC: SourceId = SourceId(2);
const NOW: f64 = 1_764_496_800.0;

fn q(name: &str, unit: Option<&str>) -> PromQuery {
    PromQuery {
        name: name.into(),
        query: "rate(node_cpu_seconds_total{mode!=\"idle\"}[5m])".into(),
        unit: unit.map(Into::into),
    }
}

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

#[test]
fn instant_url_encodes_the_query() {
    let url = instant_url("http://prom:9090/", &q("cpu", None));
    assert_eq!(
        url,
        "http://prom:9090/api/v1/query?query=rate%28node_cpu_seconds_total%7Bmode%21%3D%22idle%22%7D%5B5m%5D%29"
    );
}

#[test]
fn range_url_has_start_end_step() {
    let mut query = q("cpu", None);
    query.query = "up == 1".into();
    let url = range_url("http://prom:9090", &query, 1_000, 2_000, 60);
    assert_eq!(
        url,
        "http://prom:9090/api/v1/query_range?query=up%20%3D%3D%201&start=1000&end=2000&step=60"
    );
}

#[test]
fn parse_vector_with_one_series() {
    let body = include_str!("fixtures/prometheus/vector_one.json");
    let diffs = parse_instant(SRC, &q("cpu_load", Some("%")), body, NOW).unwrap();
    assert_eq!(diffs.len(), 1);
    let (id, s) = added(&diffs[0]);
    assert_eq!(*id, EntityRef::new(SRC, "sensor.cpu_load"));
    assert_eq!(&*s.state, "0.4166666666666667");
    assert_eq!(str_attr(s, "unit_of_measurement"), Some("%"));
    assert_eq!(str_attr(s, "friendly_name"), Some("cpu_load"));
    assert_eq!(s.last_updated, NOW);
    assert_eq!(s.last_changed, NOW);
    assert!(
        s.attributes.windows(2).all(|w| w[0].0 < w[1].0),
        "attributes are key-sorted"
    );
}

#[test]
fn parse_vector_with_many_series_gets_label_suffixes_and_drops_nan() {
    let body = include_str!("fixtures/prometheus/vector_many.json");
    let diffs = parse_instant(SRC, &q("disk_free", Some("B")), body, NOW).unwrap();
    let ids: Vec<&str> = diffs.iter().map(|d| d.id().id.as_str()).collect();
    // `/boot` is NaN and dropped; `__name__` is not part of the suffix; ids sorted
    assert_eq!(
        ids,
        vec![
            "sensor.disk_free_nas_9100",
            "sensor.disk_free_nas_9100_srv_data"
        ]
    );
    let (_, root) = added(&diffs[0]);
    assert_eq!(&*root.state, "55000000000");
    assert_eq!(
        str_attr(root, "friendly_name"),
        Some("disk_free (nas:9100, /)")
    );
    let again = parse_instant(SRC, &q("disk_free", Some("B")), body, NOW).unwrap();
    assert_eq!(diffs, again, "deterministic");
}

#[test]
fn parse_empty_vector() {
    let body = include_str!("fixtures/prometheus/vector_empty.json");
    assert_eq!(
        parse_instant(SRC, &q("x", None), body, NOW).unwrap(),
        vec![]
    );
}

#[test]
fn parse_scalar() {
    let body = include_str!("fixtures/prometheus/scalar.json");
    let diffs = parse_instant(SRC, &q("answer", None), body, NOW).unwrap();
    assert_eq!(diffs.len(), 1);
    let (id, s) = added(&diffs[0]);
    assert_eq!(id.id.as_str(), "sensor.answer");
    assert_eq!(&*s.state, "42");
    assert_eq!(str_attr(s, "unit_of_measurement"), None);
}

#[test]
fn nan_scalar_is_dropped() {
    let body = include_str!("fixtures/prometheus/scalar_nan.json");
    assert_eq!(
        parse_instant(SRC, &q("x", None), body, NOW).unwrap(),
        vec![]
    );
}

#[test]
fn error_body_is_an_api_error() {
    let body = include_str!("fixtures/prometheus/error.json");
    match parse_instant(SRC, &q("x", None), body, NOW) {
        Err(SourceError::Api(msg)) => {
            assert!(msg.contains("bad_data"), "{msg}");
            assert!(msg.contains("parse error"), "{msg}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(parse_range(body), Err(SourceError::Api(_))));
}

#[test]
fn garbage_is_a_json_error() {
    assert!(matches!(
        parse_instant(SRC, &q("x", None), "<html>502</html>", NOW),
        Err(SourceError::Json(_))
    ));
    assert!(matches!(
        parse_instant(SRC, &q("x", None), "{\"status\":\"success\"}", NOW),
        Err(SourceError::Json(_))
    ));
}

#[test]
fn matrix_is_not_an_instant_result() {
    let body = include_str!("fixtures/prometheus/matrix.json");
    assert!(matches!(
        parse_instant(SRC, &q("x", None), body, NOW),
        Err(SourceError::Api(_))
    ));
}

#[test]
fn too_large_body_is_refused() {
    let body = " ".repeat(MAX_BODY_BYTES + 1);
    assert_eq!(
        parse_instant(SRC, &q("x", None), &body, NOW),
        Err(SourceError::TooLarge)
    );
    assert_eq!(parse_range(&body), Err(SourceError::TooLarge));
}

#[test]
fn parse_range_drops_non_finite_points() {
    let body = include_str!("fixtures/prometheus/matrix.json");
    let points = parse_range(body).unwrap();
    assert_eq!(
        points,
        vec![
            (1_764_493_200.0, 0.31),
            (1_764_493_260.0, 0.35),
            (1_764_493_440.0, 0.52)
        ]
    );
}

#[test]
fn parse_empty_range() {
    let body = include_str!("fixtures/prometheus/matrix_empty.json");
    assert_eq!(parse_range(body).unwrap(), vec![]);
}

#[test]
fn range_backfill_fills_history() {
    let mut store = HistoryStore::new();
    let id = EntityRef::new(SRC, "sensor.cpu_load");
    let s = store.bind(&id).unwrap();
    store.set_now(1_764_493_500.0);
    let points = parse_range(include_str!("fixtures/prometheus/matrix.json")).unwrap();
    store.backfill(s, &points);
    let filled = store.buckets(s).1.filter(|b| !b.is_empty()).count();
    assert_eq!(filled, 3);
}
