//! Glances (P7.5.2): bodies of the REST API v4 (`/api/4/cpu`, `/api/4/mem`, `/api/4/fs`,
//! `/api/4/containers`) become synthetic entities named after the server:
//! `sensor.<server>_cpu`, `sensor.<server>_mem`, `sensor.<server>_fs_<mount>` (all %),
//! and `binary_sensor.<server>_<container>` (`on` while running). Sans-io.
//!
//! P8.6.1 (plan decision D21) adds `/api/4/network` (the busiest interface except `lo`:
//! `sensor.<server>_network_in_<if>` / `_network_out_<if>` in Mbit/s), `/api/4/load`
//! (`sensor.<server>_load_1m`), `/api/4/uptime` (`sensor.<server>_uptime`, the boot time),
//! `/api/4/sensors` (`sensor.<server>_cpu_temp`), the containers' `uptime`, and
//! `/api/4/system` + `/api/4/core` (`sensor.<server>_system`: "Ubuntu 24.04 · 4 cores").
//! The names follow the dashboard's automatic tiles.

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
        if let Some(up) = o
            .get("uptime")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
        {
            attrs.push(("uptime", s(up)));
        }
        let id = format!("binary_sensor.{server}_{}", slug(name));
        let state = if running { "on" } else { "off" };
        out.push(entity(source, &id, state, attrs, now_s));
    }
    Ok(finish(out))
}

/// `/api/4/network` → the busiest interface other than `lo` (by bytes since boot):
/// `sensor.<server>_network_in_<if>` and `…_network_out_<if>`, the current rate in Mbit/s.
pub fn parse_network(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let list = v.as_array().ok_or_else(|| shape("interface list"))?;
    let total = |o: &Map<String, Value>| {
        num(o, "bytes_all_gauge")
            .or_else(|| Some(num(o, "bytes_recv_gauge")? + num(o, "bytes_sent_gauge")?))
            .or_else(|| num(o, "bytes_all"))
            .unwrap_or(0.0)
    };
    let busiest = list
        .iter()
        .filter_map(Value::as_object)
        .filter(|o| {
            o.get("interface_name")
                .and_then(Value::as_str)
                .is_some_and(|n| n != "lo")
        })
        .max_by(|a, b| total(a).total_cmp(&total(b)));
    let Some(o) = busiest else {
        return Ok(Vec::new());
    };
    let name = o
        .get("interface_name")
        .and_then(Value::as_str)
        .ok_or_else(|| shape("interface_name"))?;
    // bytes per second: the rate field, else the delta over the update interval
    let rate = |dir: &str| {
        num(o, &format!("bytes_{dir}_rate_per_sec")).or_else(|| {
            let d = num(o, &format!("bytes_{dir}"))?;
            let t = num(o, "time_since_update").filter(|t| *t > 0.0)?;
            Some(d / t)
        })
    };
    let server = slug(server_name);
    let mut out = Vec::with_capacity(2);
    for (dir, key, word) in [("recv", "in", "in"), ("sent", "out", "out")] {
        let Some(bps) = rate(dir) else { continue };
        let mbit = (bps * 8.0 / 1e6 * 100.0).round() / 100.0;
        let Some(state) = num_state(mbit) else {
            continue;
        };
        let id = format!("sensor.{server}_network_{key}_{}", slug(name));
        let friendly = format!("{server_name} network {word} ({name})");
        out.push(entity(
            source,
            &id,
            &state,
            vec![
                ("friendly_name", s(&friendly)),
                ("unit_of_measurement", s("Mbit/s")),
                ("state_class", s("measurement")),
                ("interface", s(name)),
            ],
            now_s,
        ));
    }
    Ok(out)
}

/// `/api/4/load` → `sensor.<server>_load_1m`, with the 5 and 15 minute values and the
/// core count.
pub fn parse_load(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let o = object(&v)?;
    let Some(state) = num(o, "min1").and_then(num_state) else {
        return Err(shape("min1"));
    };
    let mut attrs = vec![
        ("friendly_name", s(&format!("{server_name} load"))),
        ("state_class", s("measurement")),
    ];
    for (attr, key) in [
        ("load_5m", "min5"),
        ("load_15m", "min15"),
        ("cores", "cpucore"),
    ] {
        if let Some(x) = num(o, key) {
            attrs.push((attr, AttrValue::Num(x)));
        }
    }
    let id = format!("sensor.{}_load_1m", slug(server_name));
    Ok(vec![entity(source, &id, &state, attrs, now_s)])
}

/// Seconds in Glances' uptime text: `"12 days, 4:03:12"`, `"1 day, 0:00:05"`, `"0:42:00"`.
pub fn uptime_seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    let (days, clock) = match text.split_once(',') {
        Some((d, c)) => {
            let n: i64 = d.split_whitespace().next()?.parse().ok()?;
            (n, c.trim())
        }
        None => (0, text),
    };
    let mut parts = clock.split(':').map(|p| p.trim().parse::<i64>().ok());
    let (h, m, sec) = (
        parts.next()??,
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
    );
    if parts.next().is_some() {
        return None;
    }
    // checked: the text comes from the network (review M9)
    days.checked_mul(86_400)?
        .checked_add(h.checked_mul(3_600)?)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(sec)
}

/// Unix seconds as `YYYY-MM-DDTHH:MM:SS+00:00` (Howard Hinnant's `civil_from_days`).
pub fn iso8601(unix_s: i64) -> String {
    let days = unix_s.div_euclid(86_400);
    let secs = unix_s.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

/// `/api/4/uptime` → `sensor.<server>_uptime`: the boot time (`device_class: timestamp`).
pub fn parse_uptime(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let secs = v
        .as_str()
        .and_then(uptime_seconds)
        .or_else(|| v.as_f64().map(|x| x as i64))
        .ok_or_else(|| shape("uptime"))?;
    let boot = iso8601(now_s as i64 - secs);
    let id = format!("sensor.{}_uptime", slug(server_name));
    Ok(vec![entity(
        source,
        &id,
        &boot,
        vec![
            ("friendly_name", s(&format!("{server_name} uptime"))),
            ("device_class", s("timestamp")),
        ],
        now_s,
    )])
}

/// The CPU sensor labels, most specific first.
const CPU_LABELS: [&str; 4] = ["package id 0", "tctl", "cpu", "coretemp"];

/// `/api/4/sensors` → `sensor.<server>_cpu_temp` (°C) from the first CPU label; nothing
/// when there is none.
pub fn parse_sensors(
    source: SourceId,
    server_name: &str,
    body_text: &str,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(body_text)?;
    let list = v.as_array().ok_or_else(|| shape("sensor list"))?;
    let temps: Vec<&Map<String, Value>> = list
        .iter()
        .filter_map(Value::as_object)
        .filter(|o| {
            o.get("type")
                .and_then(Value::as_str)
                .is_none_or(|t| t.starts_with("temperature"))
        })
        .collect();
    let label = |o: &Map<String, Value>| {
        o.get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let cpu = CPU_LABELS
        .iter()
        .find_map(|want| temps.iter().find(|o| label(o).contains(want)));
    let Some(state) = cpu.and_then(|o| num(o, "value")).and_then(num_state) else {
        return Ok(Vec::new());
    };
    let id = format!("sensor.{}_cpu_temp", slug(server_name));
    Ok(vec![entity(
        source,
        &id,
        &state,
        vec![
            (
                "friendly_name",
                s(&format!("{server_name} CPU temperature")),
            ),
            ("unit_of_measurement", s("°C")),
            ("device_class", s("temperature")),
            ("state_class", s("measurement")),
        ],
        now_s,
    )])
}

/// `/api/4/system` (+ `/api/4/core`) → `sensor.<server>_system`: the kind line for the
/// dashboard ("Ubuntu 24.04 · 4 cores").
pub fn parse_system(
    source: SourceId,
    server_name: &str,
    system_body: &str,
    core_body: Option<&str>,
    now_s: f64,
) -> Result<Vec<EntityDiff>, SourceError> {
    let v = body(system_body)?;
    let o = object(&v)?;
    let text = |k: &str| o.get(k).and_then(Value::as_str).filter(|x| !x.is_empty());
    let os = text("linux_distro")
        .or_else(|| text("os_name"))
        .ok_or_else(|| shape("os_name"))?;
    let cores = core_body
        .and_then(|b| body(b).ok())
        .and_then(|c| {
            let c = c.as_object()?;
            num(c, "log").or_else(|| num(c, "phys"))
        })
        .map(|n| n as i64);
    let line = match cores {
        Some(n) => format!("{os} · {n} cores"),
        None => os.to_owned(),
    };
    let mut attrs = vec![("friendly_name", s(&format!("{server_name} system")))];
    for k in ["hostname", "os_version", "platform"] {
        if let Some(x) = text(k) {
            attrs.push((k, s(x)));
        }
    }
    let id = format!("sensor.{}_system", slug(server_name));
    Ok(vec![entity(source, &id, &line, attrs, now_s)])
}
