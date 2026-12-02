//! Home Assistant add-on mode (P8.13.1, ADR 0048, plan D39).
//!
//! Inside the add-on container the Supervisor sets `SUPERVISOR_TOKEN`. The hub then:
//! - connects to Home Assistant through the Supervisor's proxy, `ws://supervisor/core/websocket`,
//!   with that token (no URL and no login for the user)
//! - keeps every file below `/data` (persisted and part of HA backups)
//! - reads its startup options from `/data/options.json` (written by the Supervisor from the
//!   add-on's configuration tab): `log_level`, `web`, `direct_port`, `admin_users`

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use floorlight_ha::Token;

use crate::io_thread::IoConfig;
use crate::paths::Paths;

/// Home Assistant's WebSocket API behind the Supervisor proxy.
pub const SUPERVISOR_WS: &str = "ws://supervisor/core/websocket";
/// The add-on's persistent directory.
pub const DATA_DIR: &str = "/data";
/// The ingress port of the add-on's `config.yaml` (`ingress_port`).
pub const INGRESS_PORT: u16 = 7421;

/// The add-on configuration tab (ADR 0048: startup options only).
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct AddonOptions {
    pub log_level: String,
    /// Serve the web client (the panel).
    pub web: bool,
    /// Publish 7420 for native clients that pair with a code.
    pub direct_port: bool,
    /// HA user ids that are admins when the Supervisor token may not read the user list.
    pub admin_users: Vec<String>,
}

impl Default for AddonOptions {
    fn default() -> Self {
        Self {
            log_level: "info".into(),
            web: true,
            direct_port: true,
            admin_users: Vec::new(),
        }
    }
}

impl AddonOptions {
    /// Parses `options.json`; a broken or missing file gives the defaults (and a warning).
    pub fn parse(text: Option<&str>) -> Self {
        match text.map(serde_json::from_str::<Self>) {
            Some(Ok(o)) => o,
            Some(Err(e)) => {
                tracing::warn!(error = %e, "cannot read the add-on options; using defaults");
                Self::default()
            }
            None => Self::default(),
        }
    }
}

/// The add-on environment, when this process runs as the Home Assistant add-on.
#[derive(Clone, Debug)]
pub struct AddonEnv {
    pub token: Token,
    pub ingress_port: u16,
    pub data: PathBuf,
    pub options: AddonOptions,
}

impl AddonEnv {
    /// Detects the add-on from `SUPERVISOR_TOKEN`; `None` everywhere else.
    pub fn from_env() -> Option<Self> {
        Self::detect(
            |k| std::env::var(k).ok(),
            Path::new(DATA_DIR),
            |p| std::fs::read_to_string(p).ok(),
        )
    }

    /// [`AddonEnv::from_env`] with the environment, the data dir and the file read given.
    pub fn detect(
        env: impl Fn(&str) -> Option<String>,
        data: &Path,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Option<Self> {
        let token = env("SUPERVISOR_TOKEN").filter(|t| !t.trim().is_empty())?;
        let options = AddonOptions::parse(read(&data.join("options.json")).as_deref());
        Some(Self {
            token: Token::new(token.trim()),
            ingress_port: INGRESS_PORT,
            data: data.to_path_buf(),
            options,
        })
    }

    /// Every floorlight file below the data dir.
    pub fn paths(&self) -> Paths {
        Paths::with_root(&self.data)
    }

    /// The HA connection through the Supervisor proxy with the Supervisor token.
    pub fn io_config(&self) -> IoConfig {
        IoConfig {
            ha_url: SUPERVISOR_WS.into(),
            token: self.token.clone(),
            ca_file: None,
            refresh: None,
        }
    }

    /// Where the hub listens for paired clients: every interface with `direct_port`, else
    /// only inside the container.
    pub fn hub_bind_addr(&self) -> &'static str {
        if self.options.direct_port {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        }
    }
}

/// The Supervisor's REST API inside the add-on container.
pub const SUPERVISOR_API: &str = "http://supervisor";
/// The marker in the data dir: the sidebar panel was handled once (F9).
pub const PANEL_MARKER: &str = "sidebar-panel-set";
/// Pauses between retries when the Supervisor is still starting at boot (review M5).
pub const SIDEBAR_RETRY_DELAYS: &[Duration] = &[
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// Outcome of [`ensure_sidebar_panel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sidebar {
    /// Turned on on a fresh install.
    TurnedOn,
    /// Handled on an earlier start; left alone.
    AlreadyDone,
    /// Existing pre-1.1 install without marker; kept the user's setting (review I2).
    KeptExisting,
}

/// Failure of [`ensure_sidebar_panel`]; `retry` is true for transport errors and 5xx.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarError {
    pub message: String,
    pub retry: bool,
}

impl fmt::Display for SidebarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// Whether `paths` already holds state from a previous install (review I2), checked before
/// the hub creates its files on this start.
pub fn has_floorlight_data(paths: &Paths) -> bool {
    if paths.hub_config_file().exists() || paths.config_file().exists() || paths.hub_dir().exists()
    {
        return true;
    }
    std::fs::read_dir(&paths.houses_dir)
        .ok()
        .is_some_and(|mut entries| entries.next().is_some())
}

/// Turns on "Show in sidebar" for this add-on once on a fresh install (F9): sets its own
/// `ingress_panel` through the Supervisor API (`POST /addons/self/options`, open to every
/// add-on for `self` without `hassio_api`) and writes [`PANEL_MARKER`] into `data`, so a
/// user who turns it off later keeps that choice. An existing pre-1.1 install
/// (`existing_install = true`) only writes the marker without changing the panel (review
/// I2). An error leaves no marker, so the next start tries again.
pub fn ensure_sidebar_panel(
    base: &str,
    token: &Token,
    data: &Path,
    existing_install: bool,
) -> Result<Sidebar, SidebarError> {
    let marker = data.join(PANEL_MARKER);
    if marker.exists() {
        return Ok(Sidebar::AlreadyDone);
    }
    if existing_install {
        std::fs::write(&marker, b"1\n").map_err(|e| SidebarError {
            message: format!("{}: {e}", marker.display()),
            retry: false,
        })?;
        return Ok(Sidebar::KeptExisting);
    }
    let url = format!("{}/addons/self/options", base.trim_end_matches('/'));
    let agent = crate::artwork::http_agent(None, false);
    let res = agent
        .post(&url)
        .header("Authorization", &format!("Bearer {}", token.expose()))
        .header("Content-Type", "application/json")
        .send(r#"{"ingress_panel":true}"#)
        .map_err(|e| SidebarError {
            message: e.to_string(),
            retry: true,
        })?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        let retry = status >= 500 || status == 408 || status == 429;
        return Err(SidebarError {
            message: format!("the Supervisor answered {status}"),
            retry,
        });
    }
    std::fs::write(&marker, b"1\n").map_err(|e| SidebarError {
        message: format!("{}: {e}", marker.display()),
        retry: false,
    })?;
    Ok(Sidebar::TurnedOn)
}

/// Calls [`ensure_sidebar_panel`], retrying after each pause in `delays` on transport
/// errors and 5xx (review M5). 4xx stops immediately.
pub fn sidebar_with_retries(
    base: &str,
    token: &Token,
    data: &Path,
    existing_install: bool,
    delays: &[Duration],
) -> Result<Sidebar, SidebarError> {
    let mut attempt = 0;
    loop {
        match ensure_sidebar_panel(base, token, data, existing_install) {
            Ok(done) => return Ok(done),
            Err(e) if !e.retry => return Err(e),
            Err(e) => {
                let Some(&pause) = delays.get(attempt) else {
                    return Err(e);
                };
                attempt += 1;
                std::thread::sleep(pause);
            }
        }
    }
}

impl AddonEnv {
    /// [`sidebar_with_retries`] on a worker thread against the real Supervisor; failures
    /// are only logged (the panel then stays as the user set it). Checks for existing
    /// floorlight state before spawning so the hub's own startup files do not look like an
    /// existing install.
    pub fn spawn_sidebar_panel(&self) {
        let existing = has_floorlight_data(&self.paths());
        let token = self.token.clone();
        let data = self.data.clone();
        let spawned = std::thread::Builder::new()
            .name("addon-sidebar".into())
            .spawn(move || {
                match sidebar_with_retries(
                    SUPERVISOR_API,
                    &token,
                    &data,
                    existing,
                    SIDEBAR_RETRY_DELAYS,
                ) {
                    Ok(Sidebar::TurnedOn) => tracing::info!("turned on the sidebar panel"),
                    Ok(Sidebar::AlreadyDone | Sidebar::KeptExisting) => {}
                    Err(e) => tracing::warn!(error = %e, "cannot turn on the sidebar panel"),
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "cannot start the sidebar panel thread");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_with(token: Option<&'static str>) -> impl Fn(&str) -> Option<String> {
        move |k| {
            (k == "SUPERVISOR_TOKEN")
                .then_some(token)
                .flatten()
                .map(Into::into)
        }
    }

    /// P8.13.1: the add-on connects through the Supervisor proxy with its token.
    #[test]
    fn addon_mode_uses_supervisor_ws() {
        assert!(AddonEnv::detect(env_with(None), Path::new("/data"), |_| None).is_none());
        assert!(AddonEnv::detect(env_with(Some(" ")), Path::new("/data"), |_| None).is_none());
        let a =
            AddonEnv::detect(env_with(Some("sup-token")), Path::new("/data"), |_| None).unwrap();
        let io = a.io_config();
        assert_eq!(io.ha_url, "ws://supervisor/core/websocket");
        assert_eq!(io.token.expose(), "sup-token");
        assert!(io.refresh.is_none() && io.ca_file.is_none());
        crate::args::validate_ha_url(&io.ha_url).unwrap();
        assert_eq!(a.ingress_port, 7421);
    }

    /// P8.13.1: config, houses, cache and backups all live below /data.
    #[test]
    fn addon_paths_under_data() {
        let a = AddonEnv::detect(env_with(Some("t")), Path::new("/data"), |_| None).unwrap();
        let p = a.paths();
        for d in [
            &p.config_dir,
            &p.houses_dir,
            &p.cache_dir,
            &p.backups_dir,
            &p.hub_dir(),
            &p.hub_config_file(),
            &p.credentials_file(),
        ] {
            assert!(d.starts_with("/data"), "{}", d.display());
        }
    }

    #[test]
    fn options_parse_with_defaults() {
        let a = AddonEnv::detect(env_with(Some("t")), Path::new("/data"), |p| {
            (p == Path::new("/data/options.json"))
                .then(|| r#"{"log_level":"debug","direct_port":false,"admin_users":["a1"]}"#.into())
        })
        .unwrap();
        assert_eq!(a.options.log_level, "debug");
        assert!(a.options.web, "missing keys keep their default");
        assert!(!a.options.direct_port);
        assert_eq!(a.options.admin_users, ["a1"]);
        assert_eq!(a.hub_bind_addr(), "127.0.0.1");
        assert_eq!(
            AddonOptions::parse(Some("{broken")),
            AddonOptions::default()
        );
        assert_eq!(AddonOptions::default().log_level, "info");
    }
}
