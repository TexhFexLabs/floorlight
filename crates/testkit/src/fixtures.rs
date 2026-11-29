//! Recorded and synthetic Home Assistant fixtures.

use serde_json::Value;

use crate::{MockEntity, Scenario};

/// A HydroNode fixture (`fixtures/hydronode/<name>.json`): the scenario with its states,
/// and the events to fire, in order.
pub fn hydronode(name: &str) -> (Scenario, Vec<(String, Value)>) {
    let path = format!(
        "{}/fixtures/hydronode/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    let entities = v["states"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| {
                    let mut e = MockEntity::new(
                        s["entity_id"].as_str().unwrap_or_default(),
                        s["state"].as_str().unwrap_or_default(),
                    );
                    if let Some(attrs) = s["attributes"].as_object() {
                        for (k, v) in attrs {
                            e = e.with_attr(k, v.clone());
                        }
                    }
                    e
                })
                .collect()
        })
        .unwrap_or_default();
    let events = v["events"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| {
                    (
                        e["event_type"].as_str().unwrap_or_default().to_owned(),
                        e["data"].clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (
        Scenario {
            entities,
            ..Scenario::default()
        },
        events,
    )
}
