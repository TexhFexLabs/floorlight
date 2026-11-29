//! `cargo xtask capture-ha`: records Home Assistant states and events as a redacted JSON
//! fixture (P4.3.2; the owner runs it against their HA, reads the file, then shares it).
//!
//! ```text
//! FLOORLIGHT_HA_URL=wss://ha.example/api/websocket \
//!   cargo xtask capture-ha --entities 'sensor.*hydronode*,binary_sensor.*hydronode*' \
//!   --events hydronode_incident,hydronode_analysis --minutes 15 --out /tmp/hydronode.json
//! ```
//!
//! The token comes from `credentials.toml` (`FLOORLIGHT_CREDENTIALS`, else
//! `~/.config/floorlight/credentials.toml`). Redaction drops `entity_picture`,
//! `access_token` and `token`, and replaces IPv4/IPv6, e-mail and MAC addresses and URLs
//! with placeholders. Entity ids stay.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

/// Parsed arguments.
#[derive(Debug, PartialEq)]
pub struct CaptureArgs {
    pub globs: Vec<String>,
    pub events: Vec<String>,
    pub minutes: u64,
    pub out: PathBuf,
}

pub fn parse(mut it: impl Iterator<Item = String>) -> Result<CaptureArgs, String> {
    let mut a = CaptureArgs {
        globs: vec![
            "sensor.*hydronode*".into(),
            "binary_sensor.*hydronode*".into(),
        ],
        events: vec!["hydronode_incident".into(), "hydronode_analysis".into()],
        minutes: 10,
        out: PathBuf::new(),
    };
    let split = |s: String| {
        s.split(',')
            .map(|x| x.trim().to_owned())
            .filter(|x| !x.is_empty())
            .collect()
    };
    while let Some(flag) = it.next() {
        let mut v = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--entities" => a.globs = split(v()?),
            "--events" => a.events = split(v()?),
            "--minutes" => a.minutes = v()?.parse().map_err(|_| "--minutes needs a number")?,
            "--out" => a.out = PathBuf::from(v()?),
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    if a.out.as_os_str().is_empty() {
        return Err("--out <file> is required".into());
    }
    Ok(a)
}

/// `*` matches any run of characters.
pub fn glob(pattern: &str, s: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == s;
    }
    let mut rest = s;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else {
                return false;
            };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else {
            match rest.find(p) {
                Some(j) => rest = &rest[j + p.len()..],
                None => return false,
            }
        }
    }
    true
}

/// Keys removed with their values: secrets, and the location of the home (a weather
/// station's coordinates are the house's, review M2).
const DROPPED: [&str; 7] = [
    "entity_picture",
    "access_token",
    "token",
    "latitude",
    "longitude",
    "elevation",
    "gps_accuracy",
];

fn redact_str(s: &str) -> String {
    s.split_inclusive(char::is_whitespace)
        .map(|w| {
            let core = w.trim_end();
            let tail = &w[core.len()..];
            let t = core.trim_matches(|c: char| {
                matches!(
                    c,
                    ',' | ';' | '(' | ')' | '"' | '\'' | '<' | '>' | '.' | '!' | '?'
                )
            });
            let replaced = if t.contains("://") {
                Some("<url>")
            } else if t.contains('@') && t.contains('.') {
                Some("<email>")
            } else if is_ipv4(without_port(t)) {
                Some("<ipv4>")
            } else if is_mac(t) {
                Some("<mac>")
            } else if is_ipv6(t) {
                Some("<ipv6>")
            } else if is_host_path(t) {
                Some("<host>")
            } else {
                None
            };
            match replaced {
                Some(r) => format!("{}{tail}", core.replace(t, r)),
                None => w.to_owned(),
            }
        })
        .collect()
}

fn is_ipv4(t: &str) -> bool {
    let p: Vec<&str> = t.split('.').collect();
    p.len() == 4
        && p.iter()
            .all(|x| !x.is_empty() && x.len() <= 3 && x.parse::<u8>().is_ok())
}

/// `192.168.1.20:8123` → `192.168.1.20`.
fn without_port(t: &str) -> &str {
    match t.rsplit_once(':') {
        // an empty port: a trailing colon (`at 10.0.0.7:`)
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => t,
    }
}

/// A host name with a path and no scheme: `ha.local/api`.
fn is_host_path(t: &str) -> bool {
    let Some((host, _)) = t.split_once('/') else {
        return false;
    };
    let host = without_port(host);
    let mut labels = host.split('.');
    let tld_ok = host
        .rsplit('.')
        .next()
        .is_some_and(|l| l.len() >= 2 && l.chars().all(|c| c.is_ascii_alphabetic()));
    host.contains('.')
        && tld_ok
        && labels.all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

fn is_mac(t: &str) -> bool {
    let p: Vec<&str> = t.split([':', '-']).collect();
    p.len() == 6
        && p.iter()
            .all(|x| x.len() == 2 && x.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_ipv6(t: &str) -> bool {
    t.contains(':') && t.matches(':').count() >= 2 && t.parse::<std::net::Ipv6Addr>().is_ok()
}

/// Removes secrets and addresses from a captured value.
pub fn redact(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(redact_str(s)),
        Value::Array(a) => Value::Array(a.iter().map(redact).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(k, _)| !DROPPED.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), redact(v)))
                .collect::<Map<String, Value>>(),
        ),
        other => other.clone(),
    }
}

fn token() -> Result<String, String> {
    let path = std::env::var_os("FLOORLIGHT_CREDENTIALS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".config/floorlight/credentials.toml")
        });
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let t: toml::Table = text
        .parse()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    t.get("home_assistant")
        .and_then(|h| h.get("token"))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or_else(|| format!("{}: no [home_assistant] token", path.display()))
}

/// Connects, records, redacts and writes the fixture.
pub fn capture(a: &CaptureArgs) -> Result<usize, String> {
    use floorlight_ha::tokio_transport::{connect, tls_config};
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let url = std::env::var("FLOORLIGHT_HA_URL")
        .map_err(|_| "set FLOORLIGHT_HA_URL=wss://<your-ha>/api/websocket".to_string())?;
    let token = token()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let tls = tls_config(None).map_err(|e| e.to_string())?;
        let mut ws = connect(&url, &tls).await.map_err(|e| e.to_string())?;
        let send = async |v: Value, ws: &mut floorlight_ha::tokio_transport::HaSocket| {
            ws.send(Message::text(v.to_string())).await.map_err(|e| e.to_string())
        };
        let recv = async |ws: &mut floorlight_ha::tokio_transport::HaSocket| -> Result<Value, String> {
            loop {
                match ws.next().await {
                    Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).map_err(|e| e.to_string()),
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return Err(e.to_string()),
                    None => return Err("Home Assistant closed the connection".into()),
                }
            }
        };
        recv(&mut ws).await?; // auth_required
        send(json!({"type": "auth", "access_token": token}), &mut ws).await?;
        let auth = recv(&mut ws).await?;
        if auth["type"] != "auth_ok" {
            return Err(format!("authentication failed: {}", auth["type"]));
        }
        send(json!({"id": 1, "type": "get_states"}), &mut ws).await?;
        for (i, e) in a.events.iter().enumerate() {
            send(json!({"id": 10 + i, "type": "subscribe_events", "event_type": e}), &mut ws).await?;
        }
        let mut states = Vec::new();
        let mut events = Vec::new();
        let end = Instant::now() + Duration::from_secs(a.minutes * 60);
        println!("recording for {} min …", a.minutes);
        while Instant::now() < end {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(msg) = tokio::time::timeout(left, recv(&mut ws)).await else { break };
            let msg = msg?;
            if msg["id"] == 1 && msg["type"] == "result" {
                for s in msg["result"].as_array().into_iter().flatten() {
                    let id = s["entity_id"].as_str().unwrap_or_default();
                    if a.globs.iter().any(|g| glob(g, id)) {
                        states.push(json!({
                            "entity_id": id, "state": s["state"], "attributes": s["attributes"]
                        }));
                    }
                }
                println!("{} matching states", states.len());
            } else if msg["type"] == "event" {
                let ev = &msg["event"];
                events.push(json!({"event_type": ev["event_type"], "data": ev["data"]}));
                println!("event {}", ev["event_type"]);
            }
        }
        let out = redact(&json!({
            "source": format!("captured with cargo xtask capture-ha ({} min)", a.minutes),
            "states": states,
            "events": events,
        }));
        let n = states.len() + events.len();
        std::fs::write(&a.out, serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", a.out.display()))?;
        println!(
            "wrote {} — read it before you share or commit it (names, places and values stay in it)",
            a.out.display()
        );
        Ok(n)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_addresses_and_tokens() {
        let sample = json!({
            "entity_id": "sensor.garden_incidents_open",
            "attributes": {
                "host": "192.168.1.20",
                "v6": "fd00::1",
                "contact": "write to a@b.example please",
                "link": "see https://x.example/y now",
                "mac": "AA:BB:CC:DD:EE:FF",
                "access_token": "abc",
                "token": "def",
                "entity_picture": "/api/x?token=1",
                "nested": [{"ip": "10.0.0.7"}]
            }
        });
        let out = redact(&sample).to_string();
        for secret in [
            "192.168.1.20",
            "fd00::1",
            "a@b.example",
            "https://x.example/y",
            "AA:BB:CC:DD:EE:FF",
            "abc",
            "def",
            "entity_picture",
            "10.0.0.7",
        ] {
            assert!(!out.contains(secret), "{secret} in {out}");
        }
        assert!(
            out.contains("sensor.garden_incidents_open"),
            "entity ids stay"
        );
        assert!(out.contains("write to <email> please"), "{out}");
    }

    /// Review M2: addresses with a port or trailing punctuation, bare host paths and the
    /// station's location are removed too.
    #[test]
    fn redacts_ports_punctuation_and_location() {
        let sample = json!({
            "attributes": {
                "base": "192.168.1.20:8123",
                "msg": "reached at 10.0.0.7.",
                "path": "ha.local/api/states",
                "latitude": 52.52,
                "longitude": 13.405,
                "elevation": 34,
                "gps_accuracy": 5
            }
        });
        let out = redact(&sample).to_string();
        for secret in [
            "192.168.1.20",
            "10.0.0.7",
            "ha.local",
            "latitude",
            "longitude",
            "elevation",
            "gps_accuracy",
            "52.52",
        ] {
            assert!(!out.contains(secret), "{secret} in {out}");
        }
        assert!(out.contains("reached at <ipv4>"), "{out}");
    }

    #[test]
    fn globs_and_args() {
        assert!(glob("sensor.*hydronode*", "sensor.garden_hydronode_temp"));
        assert!(!glob("sensor.*hydronode*", "light.hydronode"));
        assert!(glob("sensor.garden_*", "sensor.garden_x"));
        let a = parse(
            ["--out", "/tmp/x.json", "--minutes", "3"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap();
        assert_eq!(a.minutes, 3);
        assert_eq!(a.globs.len(), 2);
        assert!(parse(std::iter::empty()).is_err());
    }
}
