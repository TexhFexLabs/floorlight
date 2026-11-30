//! Prometheus (P7.5.1): instant queries become `sensor.<name>` entities, range queries
//! become backfill points. Sans-io: the host fetches [`instant_url`] / [`range_url`] and
//! passes the body in.

use floorlight_protocol::{EntityDiff, SourceId};
use serde_json::Value;

use crate::poll::{SourceError, entity, finish, json, num_state, s, shape, url_encode};

/// One configured query.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PromQuery {
    /// The entity object id, e.g. `cpu_load` for `sensor.cpu_load`.
    pub name: Box<str>,
    /// PromQL.
    pub query: Box<str>,
    /// `unit_of_measurement`, e.g. `%`.
    pub unit: Option<Box<str>>,
}

fn base(b: &str) -> &str {
    b.trim_end_matches('/')
}

/// `<base>/api/v1/query?query=<encoded>`.
pub fn instant_url(base_url: &str, q: &PromQuery) -> String {
    format!(
        "{}/api/v1/query?query={}",
        base(base_url),
        url_encode(&q.query)
    )
}

/// `<base>/api/v1/query_range?…` from `start_s` to `end_s` (Unix seconds), one point
/// every `step_s` seconds.
pub fn range_url(base_url: &str, q: &PromQuery, start_s: i64, end_s: i64, step_s: u32) -> String {
    format!(
        "{}/api/v1/query_range?query={}&start={start_s}&end={end_s}&step={step_s}",
        base(base_url),
        url_encode(&q.query)
    )
}

/// The `data` object of a successful answer.
fn data(v: &Value) -> Result<&Value, SourceError> {
    match v.get("status").and_then(Value::as_str) {
        Some("success") => v.get("data").ok_or_else(|| shape("data")),
        Some("error") => {
            let kind = v
                .get("errorType")
                .and_then(Value::as_str)
                .unwrap_or("error");
            let msg = v.get("error").and_then(Value::as_str).unwrap_or("");
            Err(SourceError::Api(format!("{kind}: {msg}")))
        }
        _ => Err(shape("status")),
    }
}

/// `[<unix time>, "<value>"]` → the value (Prometheus sends numbers as strings, `NaN`
/// and `±Inf` included).
fn sample(v: &Value) -> Result<(f64, f64), SourceError> {
    let pair = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| shape("sample"))?;
    let t = pair[0].as_f64().ok_or_else(|| shape("sample time"))?;
    let x = pair[1]
        .as_str()
        .and_then(|x| x.trim().parse::<f64>().ok())
        .ok_or_else(|| shape("sample value"))?;
    Ok((t, x))
}

fn add(
    source: SourceId,
    q: &PromQuery,
    id_suffix: &str,
    label: &str,
    value: f64,
    now_s: f64,
) -> Option<EntityDiff> {
    let state = num_state(value)?;
    let id = if id_suffix.is_empty() {
        format!("sensor.{}", q.name)
    } else {
        format!("sensor.{}_{id_suffix}", q.name)
    };
    let friendly = if label.is_empty() {
        q.name.to_string()
    } else {
        format!("{} ({label})", q.name)
    };
    let mut attrs = vec![("friendly_name", s(&friendly))];
    if let Some(u) = &q.unit {
        attrs.push(("unit_of_measurement", s(u)));
    }
    Some(entity(source, &id, &state, attrs, now_s))
}

/// The label values of a series (sorted by label name, without `__name__`), as an id
/// suffix and as readable text.
fn labels(metric: Option<&Value>) -> (String, String) {
    let mut pairs: Vec<(&str, &str)> = metric
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(k, _)| k.as_str() != "__name__")
                .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    pairs.sort_unstable();
    let suffix: Vec<String> = pairs
        .iter()
        .map(|(_, v)| crate::poll::slug(v))
        .filter(|v| !v.is_empty())
        .collect();
    let text: Vec<&str> = pairs.iter().map(|(_, v)| *v).collect();
    (suffix.join("_"), text.join(", "))
}

/// An instant query answer (`vector` or `scalar`) as entities. A vector with more than
/// one series gets one entity per series, named `sensor.<name>_<label values>`. Series
/// whose value is not a finite number are dropped. Entity times are `now_s`.
pub fn parse_instant(
    source: SourceId,
    q: &PromQuery,
    body: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = json(body)?;
    let data = data(&v)?;
    let result = data.get("result").ok_or_else(|| shape("result"))?;
    match data.get("resultType").and_then(Value::as_str) {
        Some("scalar") => {
            let (_, x) = sample(result)?;
            Ok(add(source, q, "", "", x, now_s).into_iter().collect())
        }
        Some("vector") => {
            let series = result.as_array().ok_or_else(|| shape("result"))?;
            let many = series.len() > 1;
            let mut out = Vec::with_capacity(series.len());
            for one in series {
                let (_, x) = sample(one.get("value").ok_or_else(|| shape("value"))?)?;
                let (suffix, text) = if many {
                    labels(one.get("metric"))
                } else {
                    (String::new(), String::new())
                };
                out.extend(add(source, q, &suffix, &text, x, now_s));
            }
            Ok(finish(out))
        }
        Some(other) => Err(SourceError::Api(format!(
            "unsupported resultType `{other}` for an instant query"
        ))),
        None => Err(shape("resultType")),
    }
}

/// A range query answer (`matrix`) as `(unix seconds, value)` points for
/// `HistoryStore::backfill`. Only the first series is used; non-finite values are
/// dropped.
pub fn parse_range(body: &str) -> Result<Vec<(f64, f32)>, SourceError> {
    let v = json(body)?;
    let data = data(&v)?;
    if data.get("resultType").and_then(Value::as_str) != Some("matrix") {
        return Err(SourceError::Api(
            "a range query answers with a matrix".into(),
        ));
    }
    let series = data
        .get("result")
        .and_then(Value::as_array)
        .ok_or_else(|| shape("result"))?;
    let Some(first) = series.first() else {
        return Ok(Vec::new());
    };
    let values = first
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(|| shape("values"))?;
    let mut out = Vec::with_capacity(values.len());
    for p in values {
        let (t, x) = sample(p)?;
        let x = x as f32;
        if t.is_finite() && x.is_finite() {
            out.push((t, x));
        }
    }
    Ok(out)
}
