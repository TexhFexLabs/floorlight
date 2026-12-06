//! HA WebSocket API messages: parsing incoming frames and building outgoing ones.

use floorlight_protocol::{ATTR_MAX_DEPTH, AttrValue, Attributes};
use serde::Deserialize;
use serde_json::{Map, Number, Value, json};

/// An error object in a `result` message.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HaError {
    pub code: Box<str>,
    pub message: Box<str>,
}

/// An incoming frame, reduced to what floorlight uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    AuthRequired {
        ha_version: Box<str>,
    },
    AuthOk {
        ha_version: Box<str>,
    },
    AuthInvalid {
        message: Box<str>,
    },
    Result {
        id: u32,
        success: bool,
        result: Option<Value>,
        error: Option<HaError>,
    },
    Event {
        id: u32,
        event: Value,
    },
    Pong {
        id: u32,
    },
    /// A message type floorlight does not handle.
    Other,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "type")]
    ty: Box<str>,
    id: Option<u32>,
    ha_version: Option<Box<str>>,
    message: Option<Box<str>>,
    success: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    result: Option<Value>,
    error: Option<HaError>,
    event: Option<Value>,
}

/// Keeps `"result": null` as `Some(Value::Null)`, so "present but null" differs from "absent".
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

/// Parses one text frame. Unknown fields are ignored and unknown types map to
/// [`Incoming::Other`]; a frame with a known type but missing required fields is an error.
pub fn parse_incoming(text: &str) -> Result<Incoming, serde_json::Error> {
    let raw: Raw = serde_json::from_str(text)?;
    let missing = |field: &str| serde::de::Error::custom(format!("`{}` without `{field}`", raw.ty));
    Ok(match &*raw.ty {
        "auth_required" => Incoming::AuthRequired {
            ha_version: raw.ha_version.unwrap_or_default(),
        },
        "auth_ok" => Incoming::AuthOk {
            ha_version: raw.ha_version.unwrap_or_default(),
        },
        "auth_invalid" => Incoming::AuthInvalid {
            message: raw.message.unwrap_or_default(),
        },
        "result" => Incoming::Result {
            id: raw.id.ok_or_else(|| missing("id"))?,
            success: raw.success.unwrap_or(false),
            result: raw.result,
            error: raw.error,
        },
        "event" => Incoming::Event {
            id: raw.id.ok_or_else(|| missing("id"))?,
            event: raw.event.ok_or_else(|| missing("event"))?,
        },
        "pong" => Incoming::Pong {
            id: raw.id.ok_or_else(|| missing("id"))?,
        },
        _ => Incoming::Other,
    })
}

/// The parts of HA's `get_config` result floorlight uses (sun position, time zone).
#[derive(Clone, Debug, PartialEq)]
pub struct HaCoreConfig {
    pub latitude: f64,
    pub longitude: f64,
    pub elevation: f64,
    pub time_zone: Box<str>,
    pub version: Box<str>,
}

impl HaCoreConfig {
    pub fn from_result(result: &Value) -> Option<Self> {
        Some(Self {
            latitude: result.get("latitude")?.as_f64()?,
            longitude: result.get("longitude")?.as_f64()?,
            elevation: result
                .get("elevation")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            time_zone: result
                .get("time_zone")
                .and_then(Value::as_str)
                .unwrap_or("UTC")
                .into(),
            version: result
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
        })
    }
}

pub fn auth(token: &str) -> String {
    json!({"type": "auth", "access_token": token}).to_string()
}

pub fn subscribe_entities(id: u32) -> String {
    json!({"id": id, "type": "subscribe_entities"}).to_string()
}

/// Subscribes to one HA event type (P4.3.2).
pub fn subscribe_events(id: u32, event_type: &str) -> String {
    json!({"id": id, "type": "subscribe_events", "event_type": event_type}).to_string()
}

/// `YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM]` as Unix seconds (HA's `time_fired`).
pub fn parse_iso8601(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse().ok() };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    let mut frac = 0.0;
    if let Some(r) = rest.strip_prefix('.') {
        let n = r.bytes().take_while(u8::is_ascii_digit).count();
        frac = format!("0.{}", &r[..n]).parse().ok()?;
        rest = &r[n..];
    }
    let offset = match rest {
        "" | "Z" => 0,
        r if r.len() == 6 && (r.starts_with('+') || r.starts_with('-')) => {
            let sign = if r.starts_with('-') { -1 } else { 1 };
            sign * (r.get(1..3)?.parse::<i64>().ok()? * 3600
                + r.get(4..6)?.parse::<i64>().ok()? * 60)
        }
        _ => return None,
    };
    // days from civil (Howard Hinnant)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + h * 3600 + mi * 60 + sec - offset) as f64 + frac)
}

/// The recorder's compressed history of `entities` between two times (P4.4.2).
pub fn history_during_period(id: u32, entities: &[&str], start: &str, end: &str) -> String {
    json!({
        "id": id,
        "type": "history/history_during_period",
        "start_time": start,
        "end_time": end,
        "entity_ids": entities,
        "minimal_response": true,
        "no_attributes": true,
        "significant_changes_only": false,
    })
    .to_string()
}

/// The HA user list (admin only; P8.13.1).
pub fn auth_list(id: u32) -> String {
    json!({"id": id, "type": "config/auth/list"}).to_string()
}

pub fn get_config(id: u32) -> String {
    json!({"id": id, "type": "get_config"}).to_string()
}

pub fn ping(id: u32) -> String {
    json!({"id": id, "type": "ping"}).to_string()
}

/// A request without parameters, such as `config/entity_registry/list`.
pub fn list(id: u32, kind: &str) -> String {
    json!({ "id": id, "type": kind }).to_string()
}

pub fn call_service(
    id: u32,
    domain: &str,
    service: &str,
    entity_id: &str,
    data: &Attributes,
) -> String {
    let service_data: Map<String, Value> = data
        .iter()
        .map(|(k, v)| (k.to_string(), attr_to_json(v)))
        .collect();
    json!({
        "id": id,
        "type": "call_service",
        "domain": domain,
        "service": service,
        "target": {"entity_id": entity_id},
        "service_data": service_data,
    })
    .to_string()
}

/// Integral numbers become JSON integers: HA service schemas often expect ints.
pub fn attr_to_json(v: &AttrValue) -> Value {
    match v {
        AttrValue::Null => Value::Null,
        AttrValue::Bool(b) => Value::Bool(*b),
        AttrValue::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 9.0e15 {
                Value::Number(Number::from(*n as i64))
            } else {
                Number::from_f64(*n).map_or(Value::Null, Value::Number)
            }
        }
        AttrValue::Str(s) => Value::String(s.to_string()),
        AttrValue::List(l) => Value::Array(l.iter().map(attr_to_json).collect()),
        AttrValue::Map(m) => Value::Object(
            m.iter()
                .map(|(k, v)| (k.to_string(), attr_to_json(v)))
                .collect(),
        ),
    }
}

/// JSON → attribute value. Objects become key-sorted maps. A list or object that
/// would nest deeper than [`ATTR_MAX_DEPTH`] becomes `Null`, so every forwarded value
/// decodes again on the clients (quality Q-HUB-2).
pub fn json_to_attr(v: &Value) -> AttrValue {
    json_to_attr_at(v, 0)
}

fn json_to_attr_at(v: &Value, depth: usize) -> AttrValue {
    match v {
        Value::Null => AttrValue::Null,
        Value::Bool(b) => AttrValue::Bool(*b),
        Value::Number(n) => AttrValue::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => AttrValue::Str(s.as_str().into()),
        Value::Array(_) | Value::Object(_) if depth >= ATTR_MAX_DEPTH => AttrValue::Null,
        Value::Array(a) => {
            AttrValue::List(a.iter().map(|v| json_to_attr_at(v, depth + 1)).collect())
        }
        Value::Object(o) => AttrValue::Map(json_to_attrs_at(o, depth + 1)),
    }
}

/// A JSON object → key-sorted attributes.
pub fn json_to_attrs(o: &Map<String, Value>) -> Attributes {
    json_to_attrs_at(o, 0)
}

fn json_to_attrs_at(o: &Map<String, Value>, depth: usize) -> Attributes {
    let mut attrs: Attributes = o
        .iter()
        .map(|(k, v)| (k.as_str().into(), json_to_attr_at(v, depth)))
        .collect();
    attrs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    attrs
}

#[cfg(test)]
mod time_tests {
    use super::parse_iso8601;

    /// Review N1: a non-ASCII offset is rejected, not a panic.
    #[test]
    fn non_ascii_offset_is_none() {
        assert_eq!(parse_iso8601("2026-11-29T12:00:00+0é00"), None);
        assert_eq!(parse_iso8601("2026-11-29T12:00:00+é:00"), None);
    }

    #[test]
    fn iso8601_forms() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(
            parse_iso8601("2026-11-29T12:00:00+00:00"),
            Some(1_795_953_600.0)
        );
        assert_eq!(
            parse_iso8601("2026-11-29T13:00:00+01:00"),
            Some(1_795_953_600.0)
        );
        assert_eq!(
            parse_iso8601("2024-02-29T00:00:00.25Z"),
            Some(1_709_164_800.25)
        );
        assert_eq!(parse_iso8601("nonsense"), None);
    }
}

#[cfg(test)]
mod attr_tests {
    use floorlight_protocol::{ATTR_MAX_DEPTH, AttrValue, decode, encode};
    use serde_json::{Value, json};

    use super::json_to_attr;

    fn depth(v: &AttrValue) -> usize {
        match v {
            AttrValue::List(l) => 1 + l.iter().map(depth).max().unwrap_or(0),
            AttrValue::Map(m) => 1 + m.iter().map(|(_, v)| depth(v)).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// Quality Q-HUB-2: HA may send deeper JSON than a client decodes; the hub caps it
    /// so every value it forwards decodes again.
    #[test]
    fn json_deeper_than_the_limit_is_capped_and_still_decodes() {
        let deep = (0..ATTR_MAX_DEPTH + 10).fold(json!(1), |inner, i| {
            if i % 2 == 0 {
                json!([inner])
            } else {
                json!({ "k": inner })
            }
        });
        let attr = json_to_attr(&deep);
        assert!(depth(&attr) <= ATTR_MAX_DEPTH);
        assert_eq!(decode::<AttrValue>(&encode(&attr)), Ok(attr));
    }

    #[test]
    fn shallow_json_is_unchanged() {
        let v: Value = json!({ "b": [1, "x", null, true], "a": { "c": [] } });
        assert_eq!(
            json_to_attr(&v),
            AttrValue::Map(vec![
                (
                    "a".into(),
                    AttrValue::Map(vec![("c".into(), AttrValue::List(vec![]))])
                ),
                (
                    "b".into(),
                    AttrValue::List(vec![
                        AttrValue::Num(1.0),
                        AttrValue::Str("x".into()),
                        AttrValue::Null,
                        AttrValue::Bool(true),
                    ])
                ),
            ])
        );
    }
}
