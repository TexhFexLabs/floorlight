//! Fixture-based tests for HA message parsing and building.

use floorlight_ha::wire::{self, Incoming};
use floorlight_ha::{HaCoreConfig, decode_compressed, parse_incoming};
use floorlight_protocol::{AttrValue, EntityDiff, SourceId, attr};
use serde_json::{Value, json};

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn event(name: &str) -> Value {
    match parse_incoming(&fixture(name)).unwrap() {
        Incoming::Event { id: 1, event } => event,
        other => panic!("expected event, got {other:?}"),
    }
}

#[test]
fn auth_messages() {
    assert_eq!(
        parse_incoming(&fixture("auth_required")).unwrap(),
        Incoming::AuthRequired {
            ha_version: "2026.11.0".into()
        }
    );
    assert_eq!(
        parse_incoming(&fixture("auth_ok")).unwrap(),
        Incoming::AuthOk {
            ha_version: "2026.11.0".into()
        }
    );
    assert_eq!(
        parse_incoming(&fixture("auth_invalid")).unwrap(),
        Incoming::AuthInvalid {
            message: "Invalid access token or password".into()
        }
    );
}

#[test]
fn results_and_pong() {
    assert_eq!(
        parse_incoming(&fixture("result_ok")).unwrap(),
        Incoming::Result {
            id: 3,
            success: true,
            result: Some(Value::Null),
            error: None
        }
    );
    match parse_incoming(&fixture("result_err")).unwrap() {
        Incoming::Result {
            id: 4,
            success: false,
            error: Some(e),
            ..
        } => {
            assert_eq!(&*e.code, "home_assistant_error");
            assert_eq!(&*e.message, "Service light.turn_on not available");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        parse_incoming(&fixture("pong")).unwrap(),
        Incoming::Pong { id: 9 }
    );
}

#[test]
fn unknown_type_is_other_and_unknown_fields_are_tolerated() {
    assert_eq!(
        parse_incoming(r#"{"type":"something_new","x":1}"#).unwrap(),
        Incoming::Other
    );
    assert_eq!(
        parse_incoming(r#"{"type":"pong","id":2,"future_field":[1,2]}"#).unwrap(),
        Incoming::Pong { id: 2 }
    );
    assert!(parse_incoming("not json").is_err());
}

#[test]
fn core_config() {
    let Incoming::Result {
        result: Some(result),
        ..
    } = parse_incoming(&fixture("get_config_result")).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        HaCoreConfig::from_result(&result).unwrap(),
        HaCoreConfig {
            latitude: 52.52,
            longitude: 13.405,
            elevation: 34.0,
            time_zone: "Europe/Berlin".into(),
            version: "2026.11.0".into(),
        }
    );
}

#[test]
fn compressed_add() {
    let mut out = Vec::new();
    decode_compressed(&event("subscribe_entities_add"), SourceId(3), &mut out);
    assert_eq!(out.len(), 2);
    let kitchen = out
        .iter()
        .find_map(|d| match d {
            EntityDiff::Add { id, state } if id.id.as_str() == "light.kitchen" => Some((id, state)),
            _ => None,
        })
        .unwrap();
    assert_eq!(kitchen.0.source, SourceId(3));
    let state = kitchen.1;
    assert_eq!(&*state.state, "on");
    assert_eq!(
        attr(&state.attributes, "brightness"),
        Some(&AttrValue::Num(255.0))
    );
    assert_eq!(
        attr(&state.attributes, "hs_color"),
        Some(&AttrValue::List(vec![
            AttrValue::Num(30.0),
            AttrValue::Num(60.5)
        ]))
    );
    assert_eq!(attr(&state.attributes, "effect"), Some(&AttrValue::Null));
    // nested maps are key-sorted
    assert_eq!(
        attr(&state.attributes, "extra"),
        Some(&AttrValue::Map(vec![
            ("b".into(), AttrValue::Bool(true)),
            ("z".into(), AttrValue::Num(1.0))
        ]))
    );
    // attributes are key-sorted
    let keys: Vec<&str> = state.attributes.iter().map(|(k, _)| &**k).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);
    // lu defaults to lc
    assert_eq!(state.last_changed, 1764345600.123);
    assert_eq!(state.last_updated, 1764345600.123);

    let fan = out
        .iter()
        .find_map(|d| match d {
            EntityDiff::Add { id, state } if id.id.as_str() == "switch.fan" => Some(state),
            _ => None,
        })
        .unwrap();
    assert_eq!(fan.last_updated, 1764345500.5);
}

#[test]
fn compressed_change() {
    let mut out = Vec::new();
    decode_compressed(&event("subscribe_entities_change"), SourceId(0), &mut out);
    assert_eq!(out.len(), 2);
    for d in &out {
        match d {
            EntityDiff::Change {
                id,
                state,
                set_attrs,
                remove_attrs,
                last_changed,
                last_updated,
            } if id.id.as_str() == "light.kitchen" => {
                assert_eq!(state.as_deref(), Some("off"));
                assert!(set_attrs.is_empty());
                assert_eq!(
                    remove_attrs,
                    &vec![Box::<str>::from("brightness"), "hs_color".into()]
                );
                assert_eq!(*last_changed, Some(1764345700.0));
                // a state change also moves last_updated
                assert_eq!(*last_updated, Some(1764345700.0));
            }
            EntityDiff::Change {
                id,
                state,
                set_attrs,
                last_changed,
                last_updated,
                ..
            } if id.id.as_str() == "switch.fan" => {
                assert_eq!(*state, None);
                assert_eq!(
                    set_attrs,
                    &vec![("percentage".into(), AttrValue::Num(50.0))]
                );
                assert_eq!(*last_changed, None);
                assert_eq!(*last_updated, Some(1764345800.0));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn compressed_remove() {
    let mut out = Vec::new();
    decode_compressed(&event("subscribe_entities_remove"), SourceId(0), &mut out);
    assert!(matches!(&out[..], [EntityDiff::Remove { id }] if id.id.as_str() == "light.kitchen"));
}

#[test]
fn malformed_compressed_entries_are_skipped() {
    let mut out = Vec::new();
    decode_compressed(
        &json!({"a": {"light.x": {"a": {}}, "light.y": {"s": "on", "lc": 1.0}}, "r": [5]}),
        SourceId(0),
        &mut out,
    );
    assert_eq!(
        out.len(),
        1,
        "entry without state and non-string remove id are skipped"
    );
}

fn as_json(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn outgoing_messages() {
    assert_eq!(
        as_json(&wire::call_service(
            7,
            "light",
            "turn_on",
            "light.kitchen",
            &vec![]
        )),
        json!({"id":7,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.kitchen"},"service_data":{}})
    );
    assert_eq!(
        as_json(&wire::call_service(
            8,
            "light",
            "turn_on",
            "light.k",
            &vec![("brightness".into(), AttrValue::Num(10.0))]
        )),
        json!({"id":8,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.k"},"service_data":{"brightness":10}}),
        "integral numbers go out as JSON integers (HA schemas coerce to int)"
    );
    assert_eq!(
        as_json(&wire::auth("t\"ok")),
        json!({"type":"auth","access_token":"t\"ok"})
    );
    assert_eq!(
        as_json(&wire::subscribe_entities(1)),
        json!({"id":1,"type":"subscribe_entities"})
    );
    assert_eq!(
        as_json(&wire::get_config(2)),
        json!({"id":2,"type":"get_config"})
    );
    assert_eq!(as_json(&wire::ping(3)), json!({"id":3,"type":"ping"}));
}
