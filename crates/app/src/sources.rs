//! Extra upstream sources (P7.8.2, P7.5): more Home Assistant instances and poll data
//! sources (Prometheus, Glances, Uptime Kuma), configured in `hub.toml`:
//!
//! ```toml
//! [[sources]]
//! id = 2
//! kind = "home_assistant"
//! name = "Office"
//! url = "wss://office.example:8123/api/websocket"   # token: credentials.toml [sources.2]
//!
//! [[sources]]
//! id = 3
//! kind = "prometheus"
//! url = "http://prometheus:9090"
//! queries = [{ name = "nas_cpu", query = "100 - avg(rate(node_cpu_seconds_total{mode=\"idle\"}[1m])) * 100", unit = "%" }]
//! ```
//!
//! Each source runs as its own task on the I/O runtime and reports [`SourceEvent`]s through
//! one channel; the I/O loop feeds them to `Core::on_source`. Entities of source `n` are
//! written `"n:<entity id>"` in house files and dashboards. Source 0 is the primary HA.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_ha::tokio_transport::{self, HaSocket, Received, TlsConfig};
use floorlight_ha::{HaClient, HaClientConfig, Input, Outputs, Token};
use floorlight_protocol::{
    Command, CommandId, CommandOutcome, ConnectionState, EntityDiff, EntityState, SourceId,
};
use floorlight_sources::prometheus::PromQuery;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// Default poll periods.
const PROMETHEUS_PERIOD_S: u64 = 15;
const GLANCES_PERIOD_S: u64 = 15;
const KUMA_PERIOD_S: u64 = 30;
/// The shortest poll period accepted (a typo of `1` must not hammer a server).
const MIN_PERIOD_S: u64 = 5;
/// The HA client's clock tick for extra instances (pings, reconnects).
const TICK: Duration = Duration::from_secs(1);

/// One `[[sources]]` entry of `hub.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceConfig {
    /// 1…65535; 0 is the primary Home Assistant.
    pub id: u16,
    /// Shown in the settings and logs.
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub kind: SourceKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceKind {
    /// Another Home Assistant; the token is `[sources.<id>] token` in `credentials.toml`.
    HomeAssistant { url: String },
    Prometheus {
        url: String,
        queries: Vec<PromQueryConfig>,
        #[serde(default)]
        period_s: Option<u64>,
    },
    Glances {
        url: String,
        /// The entity name prefix (`sensor.<server>_cpu`).
        server: String,
        #[serde(default)]
        period_s: Option<u64>,
    },
    UptimeKuma {
        url: String,
        /// The status page slug.
        slug: String,
        #[serde(default)]
        period_s: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromQueryConfig {
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub unit: Option<String>,
}

/// Checks ids (≥ 1, unique) and URLs (http(s) for poll sources, ws(s) for HA).
pub fn validate(sources: &[SourceConfig]) -> Result<(), String> {
    let mut seen = Vec::new();
    for s in sources {
        if s.id == 0 {
            return Err("sources: id 0 is the primary Home Assistant; use 1 or higher".into());
        }
        if seen.contains(&s.id) {
            return Err(format!("sources: id {} is used twice", s.id));
        }
        seen.push(s.id);
        let (url, schemes): (&str, &[&str]) = match &s.kind {
            SourceKind::HomeAssistant { url } => (url, &["ws://", "wss://"]),
            SourceKind::Prometheus { url, .. }
            | SourceKind::Glances { url, .. }
            | SourceKind::UptimeKuma { url, .. } => (url, &["http://", "https://"]),
        };
        if !schemes.iter().any(|p| url.starts_with(p)) {
            return Err(format!(
                "sources: id {} needs a URL starting with {}",
                s.id,
                schemes.join(" or ")
            ));
        }
        if let SourceKind::Prometheus { queries, .. } = &s.kind
            && queries.is_empty()
        {
            return Err(format!(
                "sources: Prometheus source {} has no queries",
                s.id
            ));
        }
        // credentials in a URL would travel in bundles and logs (review M8)
        let authority = url
            .split_once("://")
            .map_or("", |(_, r)| r)
            .split('/')
            .next()
            .unwrap_or("");
        if authority.contains('@') {
            return Err(format!(
                "sources: id {} has user:password in its URL; floorlight keeps no secrets in hub.toml",
                s.id
            ));
        }
        if let SourceKind::UptimeKuma { slug, .. } = &s.kind
            && (slug.is_empty()
                || !slug
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        {
            return Err(format!(
                "sources: Uptime Kuma source {} needs a status page slug of letters, digits, - and _",
                s.id
            ));
        }
    }
    Ok(())
}

/// The poll period of `kind` (`None` for HA, which pushes).
pub fn period(kind: &SourceKind) -> Option<Duration> {
    let (p, default) = match kind {
        SourceKind::HomeAssistant { .. } => return None,
        SourceKind::Prometheus { period_s, .. } => (*period_s, PROMETHEUS_PERIOD_S),
        SourceKind::Glances { period_s, .. } => (*period_s, GLANCES_PERIOD_S),
        SourceKind::UptimeKuma { period_s, .. } => (*period_s, KUMA_PERIOD_S),
    };
    Some(Duration::from_secs(p.unwrap_or(default).max(MIN_PERIOD_S)))
}

/// What a source reports to the I/O loop.
#[derive(Debug)]
pub struct SourceEvent {
    pub source: SourceId,
    pub diffs: Vec<EntityDiff>,
    /// `diffs` are the source's complete entity set.
    pub snapshot_complete: bool,
    pub results: Vec<(CommandId, CommandOutcome)>,
    /// A new connection state (logged; the primary's state drives the banner).
    pub state: Option<ConnectionState>,
}

/// A command for a source (HA instances only; poll sources refuse commands).
#[derive(Debug)]
pub struct SourceCommand {
    pub id: CommandId,
    pub cmd: Command,
}

/// The running extra sources.
pub struct Sources {
    pub events: mpsc::UnboundedReceiver<SourceEvent>,
    commands: HashMap<SourceId, mpsc::UnboundedSender<SourceCommand>>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Sources {
    /// No extra sources.
    pub fn none() -> Self {
        let (_tx, events) = mpsc::unbounded_channel();
        Self {
            events,
            commands: HashMap::new(),
            tasks: Vec::new(),
        }
    }

    /// Starts every configured source on the current tokio runtime. Invalid entries are
    /// logged and skipped; the primary HA is never affected.
    pub fn spawn(
        configs: &[SourceConfig],
        credentials: Option<&Path>,
        tls: &TlsConfig,
        ca_pem: Option<&[u8]>,
    ) -> Self {
        let mut me = Self::none();
        if let Err(e) = validate(configs) {
            tracing::error!(error = %e, "hub.toml [[sources]] ignored");
            return me;
        }
        let (tx, events) = mpsc::unbounded_channel();
        me.events = events;
        for c in configs {
            let source = SourceId(c.id);
            match &c.kind {
                SourceKind::HomeAssistant { url } => {
                    let token = credentials.and_then(|p| source_token(p, c.id));
                    let Some(token) = token else {
                        tracing::error!(
                            source = c.id,
                            "no token in credentials.toml [sources.{}]",
                            c.id
                        );
                        continue;
                    };
                    let (ctx, crx) = mpsc::unbounded_channel();
                    me.commands.insert(source, ctx);
                    me.tasks.push(tokio::spawn(run_ha(
                        source,
                        url.clone(),
                        tls.clone(),
                        Token::new(&token),
                        tx.clone(),
                        crx,
                    )));
                }
                kind => {
                    let agent = crate::artwork::http_agent(ca_pem, true);
                    me.tasks.push(tokio::spawn(run_poll(
                        source,
                        kind.clone(),
                        agent,
                        tx.clone(),
                    )));
                }
            }
            tracing::info!(source = c.id, name = %c.name, "extra source started");
        }
        me
    }

    /// Routes a command to its source. `false`: no such source (or it takes no commands).
    pub fn command(&self, id: CommandId, cmd: Command) -> bool {
        let source = cmd.target().source;
        self.commands
            .get(&source)
            .is_some_and(|tx| tx.send(SourceCommand { id, cmd }).is_ok())
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

/// `[sources.<id>] token` from `credentials.toml`.
pub fn source_token(path: &Path, id: u16) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    source_token_in(&text, id)
}

/// The same, from the file's text.
pub fn source_token_in(text: &str, id: u16) -> Option<String> {
    let table: toml::Table = text.parse().ok()?;
    table
        .get("sources")?
        .get(id.to_string())?
        .get("token")?
        .as_str()
        .map(str::to_owned)
}

fn send_outputs(source: SourceId, out: &mut Outputs, tx: &mpsc::UnboundedSender<SourceEvent>) {
    if out.diffs.is_empty() && out.results.is_empty() && out.state.is_none() {
        return;
    }
    if let Some(state) = out.state {
        tracing::info!(source = source.0, ?state, "extra Home Assistant connection");
    }
    let _ = tx.send(SourceEvent {
        source,
        diffs: std::mem::take(&mut out.diffs),
        snapshot_complete: out.snapshot_complete,
        results: std::mem::take(&mut out.results),
        state: out.state,
    });
}

async fn recv_opt(socket: &mut Option<HaSocket>) -> Received {
    match socket {
        Some(s) => tokio_transport::recv(s).await,
        None => std::future::pending().await,
    }
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Another Home Assistant instance: the same sans-io client as the primary, on its own
/// task, with its entities under `source`.
async fn run_ha(
    source: SourceId,
    url: String,
    tls: TlsConfig,
    token: Token,
    tx: mpsc::UnboundedSender<SourceEvent>,
    mut commands: mpsc::UnboundedReceiver<SourceCommand>,
) {
    let start = Instant::now();
    let now_ms = || u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut ha = HaClient::new(HaClientConfig {
        token,
        source,
        jitter_seed: u64::from(source.0).wrapping_mul(0x9e37_79b9),
    });
    let mut out = Outputs::default();
    let mut socket: Option<HaSocket> = None;
    let mut open_at: Option<u64> = None;
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ha.start(now_ms(), &mut out);
    loop {
        // act on the outputs
        loop {
            send_outputs(source, &mut out, &tx);
            if let Some(at) = out.open_socket_at_ms.take() {
                open_at = Some(at);
            }
            let close = out.close_socket;
            let sends = std::mem::take(&mut out.send);
            out.clear();
            let mut failed = false;
            if let Some(s) = socket.as_mut() {
                for text in sends {
                    if tokio_transport::send(s, text).await.is_err() {
                        failed = true;
                        break;
                    }
                }
            }
            if (close || failed)
                && let Some(s) = socket.take()
            {
                tokio_transport::close(s).await;
                ha.handle(Input::Closed { now_ms: now_ms() }, &mut out);
                continue;
            }
            break;
        }
        if tx.is_closed() {
            return;
        }
        let reconnect = socket
            .is_none()
            .then_some(open_at)
            .flatten()
            .map(|ms| tokio::time::Instant::from_std(start + Duration::from_millis(ms)));
        tokio::select! {
            r = recv_opt(&mut socket) => match r {
                Received::Text(text) => ha.handle(Input::Text { text: &text, now_ms: now_ms() }, &mut out),
                Received::Closed => {
                    socket = None;
                    ha.handle(Input::Closed { now_ms: now_ms() }, &mut out);
                }
            },
            () = sleep_until_opt(reconnect) => {
                open_at = None;
                match tokio_transport::connect(&url, &tls).await {
                    Ok(s) => {
                        socket = Some(s);
                        ha.handle(Input::Opened { now_ms: now_ms() }, &mut out);
                    }
                    Err(e) => {
                        tracing::debug!(source = source.0, error = %e, "cannot reach the extra Home Assistant");
                        ha.handle(Input::Closed { now_ms: now_ms() }, &mut out);
                    }
                }
            }
            c = commands.recv() => match c {
                Some(SourceCommand { id, cmd }) => {
                    ha.handle(Input::Command { id, cmd: &cmd, now_ms: now_ms() }, &mut out);
                }
                None => return,
            },
            _ = tick.tick() => ha.handle(Input::Tick { now_ms: now_ms() }, &mut out),
        }
    }
}

fn unix_s() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// One GET, bounded in size and time (the agent's 5 s timeout); runs on the blocking pool.
fn fetch(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(floorlight_sources::MAX_BODY_BYTES as u64)
        .read_to_string()
        .map_err(|e| e.to_string())
}

fn base(url: &str) -> &str {
    url.trim_end_matches('/')
}

/// One poll of `kind`: the source's complete entity set.
fn poll_once(
    source: SourceId,
    kind: &SourceKind,
    agent: &ureq::Agent,
) -> Result<Vec<EntityDiff>, String> {
    use floorlight_sources::{glances, prometheus, uptime_kuma};
    let now = unix_s();
    let e = |e: floorlight_sources::SourceError| e.to_string();
    match kind {
        SourceKind::HomeAssistant { .. } => Ok(Vec::new()),
        SourceKind::Prometheus { url, queries, .. } => {
            let mut all = Vec::new();
            for q in queries {
                let pq = PromQuery {
                    name: q.name.as_str().into(),
                    query: q.query.as_str().into(),
                    unit: q.unit.as_deref().map(Into::into),
                };
                let body = fetch(agent, &prometheus::instant_url(base(url), &pq))?;
                all.extend(prometheus::parse_instant(source, &pq, &body, now).map_err(e)?);
            }
            Ok(all)
        }
        SourceKind::Glances { url, server, .. } => {
            let b = base(url);
            let mut all = Vec::new();
            all.extend(
                glances::parse_cpu(
                    source,
                    server,
                    &fetch(agent, &format!("{b}/api/4/cpu"))?,
                    now,
                )
                .map_err(e)?,
            );
            all.extend(
                glances::parse_mem(
                    source,
                    server,
                    &fetch(agent, &format!("{b}/api/4/mem"))?,
                    now,
                )
                .map_err(e)?,
            );
            all.extend(
                glances::parse_fs(
                    source,
                    server,
                    &fetch(agent, &format!("{b}/api/4/fs"))?,
                    now,
                )
                .map_err(e)?,
            );
            // network, load, uptime, sensors and the system line (P8.6.1, D21) are extras:
            // a missing plugin or an unreadable body never fails the poll
            let optional = |path: &str| fetch(agent, &format!("{b}/api/4/{path}")).ok();
            let mut extra = |r: Result<Vec<EntityDiff>, floorlight_sources::SourceError>,
                             what: &str| match r {
                Ok(d) => all.extend(d),
                Err(err) => {
                    tracing::debug!(source = source.0, what, error = %err, "Glances extra skipped")
                }
            };
            if let Some(body) = optional("network") {
                extra(
                    glances::parse_network(source, server, &body, now),
                    "network",
                );
            }
            if let Some(body) = optional("load") {
                extra(glances::parse_load(source, server, &body, now), "load");
            }
            if let Some(body) = optional("uptime") {
                extra(glances::parse_uptime(source, server, &body, now), "uptime");
            }
            if let Some(body) = optional("sensors") {
                extra(
                    glances::parse_sensors(source, server, &body, now),
                    "sensors",
                );
            }
            if let Some(body) = optional("system") {
                let core = optional("core");
                extra(
                    glances::parse_system(source, server, &body, core.as_deref(), now),
                    "system",
                );
            }
            // containers are optional in Glances (no Docker) and their shape changes between
            // versions: a missing or unreadable list never fails the poll (review M5)
            if let Ok(body) = fetch(agent, &format!("{b}/api/4/containers")) {
                match glances::parse_containers(source, server, &body, now) {
                    Ok(c) => all.extend(c),
                    Err(err) => {
                        tracing::debug!(source = source.0, error = %err, "Glances containers skipped")
                    }
                }
            }
            Ok(all)
        }
        SourceKind::UptimeKuma { url, slug, .. } => {
            let b = base(url);
            let page = fetch(agent, &format!("{b}/api/status-page/{slug}"))?;
            let beats = fetch(agent, &format!("{b}/api/status-page/heartbeat/{slug}"))?;
            uptime_kuma::parse_status(source, &page, &beats, now).map_err(e)
        }
    }
}

/// The last known entities with the state `unavailable` as of `now_s` (Unix seconds): a
/// failed poll must not leave stale values on screen, and the alert grace time counts
/// from the failure (Q-CORE-2).
pub fn unavailable(last: &[EntityDiff], now_s: f64) -> Vec<EntityDiff> {
    last.iter()
        .filter_map(|d| match d {
            EntityDiff::Add { id, state } => Some(EntityDiff::Add {
                id: id.clone(),
                state: EntityState {
                    state: "unavailable".into(),
                    attributes: state.attributes.clone(),
                    last_changed: now_s,
                    last_updated: now_s,
                },
            }),
            _ => None,
        })
        .collect()
}

async fn run_poll(
    source: SourceId,
    kind: SourceKind,
    agent: ureq::Agent,
    tx: mpsc::UnboundedSender<SourceEvent>,
) {
    let every = period(&kind).unwrap_or(Duration::from_secs(PROMETHEUS_PERIOD_S));
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let kind = Arc::new(kind);
    let mut last: Vec<EntityDiff> = Vec::new();
    // what a failing source shows; built once per outage, so the time of the loss stays
    let mut down: Vec<EntityDiff> = Vec::new();
    let mut failing = false;
    loop {
        tick.tick().await;
        if tx.is_closed() {
            return;
        }
        let (k, a) = (kind.clone(), agent.clone());
        let result = tokio::task::spawn_blocking(move || poll_once(source, &k, &a))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        let diffs = match result {
            Ok(d) => {
                if failing {
                    tracing::info!(source = source.0, "data source reachable again");
                }
                failing = false;
                last.clone_from(&d);
                d
            }
            Err(e) => {
                if !failing {
                    tracing::warn!(source = source.0, error = %e, "data source poll failed");
                    down = unavailable(&last, unix_s());
                }
                failing = true;
                down.clone()
            }
        };
        let _ = tx.send(SourceEvent {
            source,
            diffs,
            snapshot_complete: true,
            results: Vec::new(),
            state: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(toml_text: &str) -> Vec<SourceConfig> {
        #[derive(Deserialize)]
        struct F {
            sources: Vec<SourceConfig>,
        }
        toml::from_str::<F>(toml_text).unwrap().sources
    }

    #[test]
    fn sources_parse_from_hub_toml() {
        let s = parse(
            r#"
            [[sources]]
            id = 2
            kind = "home_assistant"
            name = "Office"
            url = "wss://office:8123/api/websocket"

            [[sources]]
            id = 3
            kind = "prometheus"
            url = "http://prom:9090"
            queries = [{ name = "cpu", query = "up", unit = "%" }]

            [[sources]]
            id = 4
            kind = "glances"
            url = "http://zima:61208"
            server = "zima"
            period_s = 2

            [[sources]]
            id = 5
            kind = "uptime_kuma"
            url = "http://kuma:3001"
            slug = "home"
            "#,
        );
        assert_eq!(s.len(), 4);
        assert!(validate(&s).is_ok());
        assert_eq!(
            period(&s[2].kind),
            Some(Duration::from_secs(MIN_PERIOD_S)),
            "clamped"
        );
        assert_eq!(period(&s[3].kind), Some(Duration::from_secs(KUMA_PERIOD_S)));
        assert_eq!(period(&s[0].kind), None);
    }

    #[test]
    fn bad_sources_are_refused() {
        let ha = |id: u16, url: &str| SourceConfig {
            id,
            name: String::new(),
            kind: SourceKind::HomeAssistant { url: url.into() },
        };
        assert!(validate(&[ha(0, "ws://a")]).is_err(), "id 0 is the primary");
        assert!(
            validate(&[ha(2, "ws://a"), ha(2, "ws://b")]).is_err(),
            "duplicate"
        );
        assert!(validate(&[ha(2, "http://a")]).is_err(), "HA needs ws(s)");
        let prom = SourceConfig {
            id: 3,
            name: String::new(),
            kind: SourceKind::Prometheus {
                url: "http://p".into(),
                queries: vec![],
                period_s: None,
            },
        };
        assert!(validate(&[prom]).is_err(), "no queries");
        let kuma = |slug: &str, url: &str| SourceConfig {
            id: 5,
            name: String::new(),
            kind: SourceKind::UptimeKuma {
                url: url.into(),
                slug: slug.into(),
                period_s: None,
            },
        };
        assert!(validate(&[kuma("home-1", "http://k:3001")]).is_ok());
        assert!(
            validate(&[kuma("a/b?x", "http://k:3001")]).is_err(),
            "slug goes into the path (M7)"
        );
        assert!(
            validate(&[kuma("home", "http://u:p@k:3001")]).is_err(),
            "no credentials in URLs (M8)"
        );
    }

    #[test]
    fn source_token_from_credentials() {
        let text = "[home_assistant]\ntoken = \"primary\"\n\n[sources.2]\ntoken = \"office\"\n";
        assert_eq!(source_token_in(text, 2).as_deref(), Some("office"));
        assert_eq!(source_token_in(text, 3), None);
    }

    #[test]
    fn failed_poll_marks_last_entities_unavailable() {
        let last = vec![EntityDiff::Add {
            id: floorlight_protocol::EntityRef::new(SourceId(3), "sensor.cpu"),
            state: EntityState {
                state: "12".into(),
                attributes: vec![],
                last_changed: 0.0,
                last_updated: 0.0,
            },
        }];
        let u = unavailable(&last, 1_800_000_000.0);
        let EntityDiff::Add { state, .. } = &u[0] else {
            panic!()
        };
        assert_eq!(&*state.state, "unavailable");
        // quality Q-CORE-2: the alert grace time counts from the failure
        assert_eq!(state.last_changed, 1_800_000_000.0);
    }
}
