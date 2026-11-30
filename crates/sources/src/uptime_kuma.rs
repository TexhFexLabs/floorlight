//! Uptime Kuma (P7.5.3): a public status page (`/api/status-page/<slug>` for the monitor
//! list, `/api/status-page/heartbeat/<slug>` for the beats) becomes one
//! `binary_sensor.kuma_<monitor slug>` connectivity entity per monitor. Sans-io.
//!
//! State from the newest beat: up → `on`, down → `off`, pending or maintenance →
//! `unknown`, no beat → `unavailable`. The `status` attribute names the Kuma status.

use floorlight_protocol::{AttrValue, EntityDiff, SourceId};
use serde_json::Value;

use crate::poll::{SourceError, entity, finish, json, s, shape, slug};

/// The body as JSON; `{"ok": false, "msg": "…"}` is an API error.
fn body(b: &str) -> Result<Value, SourceError> {
    let v = json(b)?;
    if v.get("ok").and_then(Value::as_bool) == Some(false) {
        let msg = v
            .get("msg")
            .and_then(Value::as_str)
            .unwrap_or("request refused");
        return Err(SourceError::Api(msg.to_owned()));
    }
    Ok(v)
}

/// `(entity state, status text)` for a Kuma heartbeat status.
fn state_of(status: Option<i64>) -> (&'static str, &'static str) {
    match status {
        Some(1) => ("on", "up"),
        Some(0) => ("off", "down"),
        Some(2) => ("unknown", "pending"),
        Some(3) => ("unknown", "maintenance"),
        Some(_) => ("unknown", "unknown"),
        None => ("unavailable", "no data"),
    }
}

/// The newest beat of a list (by `time`, which Kuma sends as sortable
/// `YYYY-MM-DD HH:MM:SS.mmm`; on a tie the later entry).
fn newest(beats: &[Value]) -> Option<&Value> {
    fn time(v: &Value) -> &str {
        v.get("time").and_then(Value::as_str).unwrap_or("")
    }
    beats.iter().max_by(|a, b| time(a).cmp(time(b)))
}

/// The status page and its heartbeats as entities, sorted by id.
pub fn parse_status(
    source: SourceId,
    page_body: &str,
    heartbeat_body: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let page = body(page_body)?;
    let beats = body(heartbeat_body)?;
    let groups = page
        .get("publicGroupList")
        .and_then(Value::as_array)
        .ok_or_else(|| shape("publicGroupList"))?;
    let lists = beats
        .get("heartbeatList")
        .and_then(Value::as_object)
        .ok_or_else(|| shape("heartbeatList"))?;
    let uptimes = beats.get("uptimeList").and_then(Value::as_object);

    let mut seen: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    for group in groups {
        let monitors = group
            .get("monitorList")
            .and_then(Value::as_array)
            .ok_or_else(|| shape("monitorList"))?;
        for m in monitors {
            let id = m
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| shape("monitor id"))?;
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| shape("monitor name"))?;
            let key = id.to_string();
            let beat = lists
                .get(&key)
                .and_then(Value::as_array)
                .and_then(|b| newest(b));
            let (state, status) =
                state_of(beat.map(|b| b.get("status").and_then(Value::as_i64).unwrap_or(-1)));
            let mut attrs = vec![
                ("friendly_name", s(name)),
                ("device_class", s("connectivity")),
                ("status", s(status)),
            ];
            if let Some(ping) = beat
                .and_then(|b| b.get("ping"))
                .and_then(Value::as_f64)
                .filter(|p| p.is_finite())
            {
                attrs.push(("latency_ms", AttrValue::Num(ping)));
            }
            if let Some(up) = uptimes
                .and_then(|u| u.get(&format!("{id}_24")))
                .and_then(Value::as_f64)
                .filter(|u| u.is_finite())
            {
                attrs.push((
                    "uptime_24h",
                    AttrValue::Num((up * 10_000.0).round() / 100.0),
                ));
            }
            let mut object = slug(name);
            if object.is_empty() {
                object = key;
            }
            out.push(entity(
                source,
                &format!("binary_sensor.kuma_{object}"),
                state,
                attrs,
                now_s,
            ));
        }
    }
    Ok(finish(out))
}
