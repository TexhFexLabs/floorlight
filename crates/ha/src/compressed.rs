//! Decoding of the compressed `subscribe_entities` event format.
//!
//! - `a`: id → `{s, a?, c?, lc, lu?}` (full states; `lu` defaults to `lc`)
//! - `c`: id → `{"+": {s?, a?, c?, lc?, lu?}, "-": {a: [keys]}}`
//! - `r`: list of removed ids
//!
//! Unknown keys are ignored; malformed entries are skipped with a warning.

use std::sync::Arc;

use floorlight_protocol::{EntityDiff, EntityRef, EntityState, SourceId};
use serde_json::Value;

use crate::wire::json_to_attrs;

/// Appends the diffs in one `subscribe_entities` event to `out`.
pub fn decode_compressed(event: &Value, source: SourceId, out: &mut Vec<EntityDiff>) {
    if let Some(added) = event.get("a").and_then(Value::as_object) {
        for (id, v) in added {
            let Some(state) = v.get("s").and_then(Value::as_str) else {
                tracing::warn!(entity = id.as_str(), "added entity without state skipped");
                continue;
            };
            let lc = v.get("lc").and_then(Value::as_f64).unwrap_or(0.0);
            let lu = v.get("lu").and_then(Value::as_f64).unwrap_or(lc);
            let attributes = v
                .get("a")
                .and_then(Value::as_object)
                .map(json_to_attrs)
                .unwrap_or_default();
            out.push(EntityDiff::Add {
                id: EntityRef::new(source, id),
                state: EntityState {
                    state: Arc::from(state),
                    attributes,
                    last_changed: lc,
                    last_updated: lu,
                },
            });
        }
    }
    if let Some(changed) = event.get("c").and_then(Value::as_object) {
        for (id, v) in changed {
            let plus = v.get("+");
            let get = |k: &str| plus.and_then(|p| p.get(k));
            let state = get("s").and_then(Value::as_str).map(Arc::from);
            let set_attrs = get("a")
                .and_then(Value::as_object)
                .map(json_to_attrs)
                .unwrap_or_default();
            let remove_attrs = v
                .get("-")
                .and_then(|m| m.get("a"))
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .filter_map(Value::as_str)
                        .map(Box::from)
                        .collect()
                })
                .unwrap_or_default();
            let last_changed = get("lc").and_then(Value::as_f64);
            // A state change moves last_updated too; HA omits `lu` when it equals `lc`.
            let last_updated = get("lu").and_then(Value::as_f64).or(last_changed);
            out.push(EntityDiff::Change {
                id: EntityRef::new(source, id),
                state,
                set_attrs,
                remove_attrs,
                last_changed,
                last_updated,
            });
        }
    }
    if let Some(removed) = event.get("r").and_then(Value::as_array) {
        for id in removed {
            match id.as_str() {
                Some(id) => out.push(EntityDiff::Remove {
                    id: EntityRef::new(source, id),
                }),
                None => tracing::warn!("non-string id in remove list skipped"),
            }
        }
    }
}
