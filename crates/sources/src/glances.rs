//! Glances (P7.5.2): bodies of the REST API v4 (`/api/4/cpu`, `/api/4/mem`, `/api/4/fs`,
//! `/api/4/containers`) become synthetic entities named after the server:
//! `sensor.<server>_cpu`, `sensor.<server>_mem`, `sensor.<server>_fs_<mount>` (all %),
//! and `binary_sensor.<server>_<container>` (`on` while running). Sans-io.

use floorlight_protocol::{AttrValue, EntityDiff, SourceId};
use serde_json::{Map, Value};

use crate::poll::{SourceError, entity, finish, json, num_state, s, shape, slug};

/// The body as JSON; a FastAPI error (`{"detail": "…"}`) is an API error.
fn body(b: &str) -> Result<Value, SourceError> {
    let v = json(b)?;
    if let Some(detail) = v.get("detail") {
        let msg = detail
            .as_str()
            .map_or_else(|| detail.to_string(), str::to_owned);
        return Err(SourceError::Api(msg));
    }
    Ok(v)
}

fn object(v: &Value) -> Result<&Map<String, Value>, SourceError> {
    v.as_object().ok_or_else(|| shape("object"))
}

fn num(o: &Map<String, Value>, key: &str) -> Option<f64> {
    o.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// A percentage sensor; `None` when the value is missing or not finite.
fn percent(
    source: SourceId,
    id: &str,
    friendly: &str,
    value: Option<f64>,
    mut extra: Vec<(&str, AttrValue)>,
    now_s: f64,
) -> Option<EntityDiff> {
    let state = num_state(value?)?;
    extra.extend([
        ("friendly_name", s(friendly)),
        ("unit_of_measurement", s("%")),
        ("state_class", s("measurement")),
    ]);
    Some(entity(source, id, &state, extra, now_s))
}

fn bytes<'a>(o: &Map<String, Value>, pairs: &[(&'a str, &str)]) -> Vec<(&'a str, AttrValue)> {
    pairs
        .iter()
        .filter_map(|(attr, key)| Some((*attr, AttrValue::Num(num(o, key)?))))
        .collect()
}

/// `/api/4/cpu` → `sensor.<server>_cpu` (total %).
pub fn parse_cpu(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let o = object(&v)?;
    if !o.contains_key("total") {
        return Err(shape("total"));
    }
    let id = format!("sensor.{}_cpu", slug(server_name));
    let friendly = format!("{server_name} CPU");
    Ok(
        percent(source, &id, &friendly, num(o, "total"), vec![], now_s)
            .into_iter()
            .collect(),
    )
}

/// `/api/4/mem` → `sensor.<server>_mem` (used %), with total and used bytes.
pub fn parse_mem(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let o = object(&v)?;
    if !o.contains_key("percent") {
        return Err(shape("percent"));
    }
    let id = format!("sensor.{}_mem", slug(server_name));
    let friendly = format!("{server_name} memory");
    let extra = bytes(
        o,
        &[
            ("total_bytes", "total"),
            ("used_bytes", "used"),
            ("available_bytes", "available"),
        ],
    );
    Ok(
        percent(source, &id, &friendly, num(o, "percent"), extra, now_s)
            .into_iter()
            .collect(),
    )
}

/// `/api/4/fs` → `sensor.<server>_fs_<mount slug>` (used %) per mount; `/` is `root`.
pub fn parse_fs(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let list = v.as_array().ok_or_else(|| shape("file system list"))?;
    let server = slug(server_name);
    let mut out = Vec::with_capacity(list.len());
    for fs in list {
        let o = object(fs)?;
        let mount = o
            .get("mnt_point")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("mnt_point"))?;
        let mount_slug = match slug(mount) {
            m if m.is_empty() => "root".to_owned(),
            m => m,
        };
        let id = format!("sensor.{server}_fs_{mount_slug}");
        let friendly = format!("{server_name} {mount}");
        let mut extra = bytes(
            o,
            &[
                ("size_bytes", "size"),
                ("used_bytes", "used"),
                ("free_bytes", "free"),
            ],
        );
        if let Some(dev) = o.get("device_name").and_then(Value::as_str) {
            extra.push(("device", s(dev)));
        }
        out.extend(percent(
            source,
            &id,
            &friendly,
            num(o, "percent"),
            extra,
            now_s,
        ));
    }
    Ok(finish(out))
}

/// `/api/4/containers` → `binary_sensor.<server>_<container slug>`, `on` while running,
/// with `cpu_percent` and `memory_bytes` when Glances reports them. Also takes the older
/// `{"containers": […]}` shape.
pub fn parse_containers(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let list = v
        .as_array()
        .or_else(|| v.get("containers").and_then(Value::as_array))
        .ok_or_else(|| shape("container list"))?;
    let server = slug(server_name);
    let mut out = Vec::with_capacity(list.len());
    for c in list {
        let o = object(c)?;
        let name = o
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("container name"))?;
        let status = o.get("status").and_then(Value::as_str).unwrap_or("unknown");
        let running = status.eq_ignore_ascii_case("running");
        let cpu = num(o, "cpu_percent").or_else(|| {
            o.get("cpu")
                .and_then(Value::as_object)
                .and_then(|c| num(c, "total"))
        });
        let mem = num(o, "memory_usage").or_else(|| {
            o.get("memory")
                .and_then(Value::as_object)
                .and_then(|m| num(m, "usage"))
        });
        let mut attrs = vec![
            ("friendly_name", s(name)),
            ("device_class", s("running")),
            ("status", s(status)),
        ];
        if let Some(x) = cpu {
            attrs.push(("cpu_percent", AttrValue::Num(x)));
        }
        if let Some(x) = mem {
            attrs.push(("memory_bytes", AttrValue::Num(x)));
        }
        let id = format!("binary_sensor.{server}_{}", slug(name));
        let state = if running { "on" } else { "off" };
        out.push(entity(source, &id, state, attrs, now_s));
    }
    Ok(finish(out))
}
