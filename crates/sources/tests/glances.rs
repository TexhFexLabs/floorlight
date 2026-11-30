//! Glances REST API v4 parsing (P7.5.2): recorded bodies of `/api/4/{cpu,mem,fs,containers}`
//! become synthetic entities.

use floorlight_protocol::{AttrValue, EntityDiff, EntityRef, EntityState, SourceId, attr};
use floorlight_sources::glances::{parse_containers, parse_cpu, parse_fs, parse_mem};
use floorlight_sources::{MAX_BODY_BYTES, SourceError};

const SRC: SourceId = SourceId(3);
const NOW: f64 = 1_764_496_800.0;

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

fn sorted(s: &EntityState) -> bool {
    s.attributes.windows(2).all(|w| w[0].0 < w[1].0)
}

#[test]
fn parse_cpu_total() {
    let body = include_str!("fixtures/glances/cpu.json");
    let diffs = parse_cpu(SRC, "ZimaBoard", body, NOW).unwrap();
    assert_eq!(diffs.len(), 1);
    let (id, s) = added(&diffs[0]);
    assert_eq!(*id, EntityRef::new(SRC, "sensor.zimaboard_cpu"));
    assert_eq!(&*s.state, "7.1");
    assert_eq!(str_attr(s, "unit_of_measurement"), Some("%"));
    assert_eq!(str_attr(s, "friendly_name"), Some("ZimaBoard CPU"));
    assert_eq!(str_attr(s, "state_class"), Some("measurement"));
    assert_eq!(s.last_updated, NOW);
    assert!(sorted(s));
}

#[test]
fn parse_mem_percent() {
    let body = include_str!("fixtures/glances/mem.json");
    let diffs = parse_mem(SRC, "zima", body, NOW).unwrap();
    let (id, s) = added(&diffs[0]);
    assert_eq!(id.id.as_str(), "sensor.zima_mem");
    assert_eq!(&*s.state, "37.8");
    assert_eq!(str_attr(s, "unit_of_measurement"), Some("%"));
    assert_eq!(num_attr(s, "total_bytes"), Some(8_237_817_856.0));
    assert_eq!(num_attr(s, "used_bytes"), Some(3_114_361_856.0));
    assert!(sorted(s));
}

#[test]
fn parse_fs_one_entity_per_mount() {
    let body = include_str!("fixtures/glances/fs.json");
    let diffs = parse_fs(SRC, "zima", body, NOW).unwrap();
    let ids: Vec<&str> = diffs.iter().map(|d| d.id().id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "sensor.zima_fs_boot_firmware",
            "sensor.zima_fs_root",
            "sensor.zima_fs_srv_media_data"
        ]
    );
    let (_, root) = added(&diffs[1]);
    assert_eq!(&*root.state, "24.7");
    assert_eq!(str_attr(root, "unit_of_measurement"), Some("%"));
    assert_eq!(str_attr(root, "friendly_name"), Some("zima /"));
    assert_eq!(num_attr(root, "free_bytes"), Some(44_507_099_136.0));
    assert!(sorted(root));
}

#[test]
fn parse_containers_running_or_not() {
    let body = include_str!("fixtures/glances/containers.json");
    let diffs = parse_containers(SRC, "zima", body, NOW).unwrap();
    let ids: Vec<&str> = diffs.iter().map(|d| d.id().id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "binary_sensor.zima_glances",
            "binary_sensor.zima_homeassistant",
            "binary_sensor.zima_uptime_kuma"
        ]
    );
    let (_, ha) = added(&diffs[1]);
    assert_eq!(&*ha.state, "on");
    assert_eq!(num_attr(ha, "cpu_percent"), Some(2.31));
    assert_eq!(num_attr(ha, "memory_bytes"), Some(412_160_000.0));
    assert_eq!(str_attr(ha, "status"), Some("running"));
    assert_eq!(str_attr(ha, "device_class"), Some("running"));
    assert_eq!(str_attr(ha, "friendly_name"), Some("homeassistant"));
    assert!(sorted(ha));
    // only `cpu.total` and `memory.usage` (no flat fields): still read
    let (_, gl) = added(&diffs[0]);
    assert_eq!(num_attr(gl, "cpu_percent"), Some(0.84));
    assert_eq!(num_attr(gl, "memory_bytes"), Some(61_440_000.0));
    // stopped: off, no memory figure
    let (_, kuma) = added(&diffs[2]);
    assert_eq!(&*kuma.state, "off");
    assert_eq!(num_attr(kuma, "memory_bytes"), None);
}

#[test]
fn v3_style_containers_object_is_read() {
    let body = format!(
        "{{\"containers\": {}}}",
        include_str!("fixtures/glances/containers.json")
    );
    assert_eq!(parse_containers(SRC, "zima", &body, NOW).unwrap().len(), 3);
}

#[test]
fn no_containers() {
    let body = include_str!("fixtures/glances/containers_empty.json");
    assert_eq!(parse_containers(SRC, "zima", body, NOW).unwrap(), vec![]);
}

#[test]
fn not_found_body_is_an_api_error() {
    let body = include_str!("fixtures/glances/not_found.json");
    for parse in [parse_cpu, parse_mem, parse_fs, parse_containers] {
        match parse(SRC, "zima", body, NOW) {
            Err(SourceError::Api(m)) => assert!(m.contains("Unknown plugin"), "{m}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn wrong_shape_is_a_json_error() {
    assert!(matches!(
        parse_cpu(SRC, "zima", "[1, 2]", NOW),
        Err(SourceError::Json(_))
    ));
    assert!(matches!(
        parse_fs(SRC, "zima", "{\"total\": 1}", NOW),
        Err(SourceError::Json(_))
    ));
    assert!(matches!(
        parse_mem(SRC, "zima", "not json", NOW),
        Err(SourceError::Json(_))
    ));
}

#[test]
fn missing_percent_drops_the_entity() {
    let body = r#"[{"mnt_point": "/", "percent": null}]"#;
    assert_eq!(parse_fs(SRC, "zima", body, NOW).unwrap(), vec![]);
}

#[test]
fn too_large_body_is_refused() {
    let body = " ".repeat(MAX_BODY_BYTES + 1);
    assert_eq!(
        parse_cpu(SRC, "zima", &body, NOW),
        Err(SourceError::TooLarge)
    );
    assert_eq!(
        parse_containers(SRC, "zima", &body, NOW),
        Err(SourceError::TooLarge)
    );
}
