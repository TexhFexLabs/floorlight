//! Command line: a hand-rolled parser for a handful of flags (no `clap`, ADR 0031 add. 1).

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchScenario {
    Idle,
    /// `idle` with live traffic on a visible sensor (P4.1.2).
    IdleLive,
    Orbit,
    /// `orbit` with every lamp on, so every glow is drawn (P5.1.1).
    OrbitLit,
    Toggle,
    Startup,
    /// Static 3D scene with egui hover sweeps and panel open/close (P8.2.1).
    UiAnim,
    /// `orbit` at quality Ultra, 1440 × 900 logical at 2× (ADR 0045, P8.9.6).
    OrbitUltra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Role {
    /// App and core in one process, no listener (ADR 0004).
    #[default]
    Standalone,
    /// Core plus hub server, no window (a headless hub).
    Hub,
    /// Core, hub server and the local UI in one process.
    HubApp,
    /// A UI that connects to a hub (`--connect host[:port]`, P3.2.1).
    Client,
}

impl Role {
    /// `true` if this role runs the hub server.
    pub fn serves(self) -> bool {
        matches!(self, Self::Hub | Self::HubApp)
    }
}

/// A one-shot command instead of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cli {
    /// `floorlight hub pair --role <role>`: ask the running hub for a pairing code.
    HubPair { role: floorlight_protocol::Role },
    /// `floorlight import <file> [--with-secrets]`: a house or bundle, without a window.
    Import { file: PathBuf, with_secrets: bool },
    /// `floorlight pair --connect <host[:port]> --code <code> [--name <n>]
    /// [--fingerprint <hex>]`: pairs the client role without a window.
    Pair {
        connect: String,
        code: String,
        name: Option<String>,
        fingerprint: Option<[u8; 32]>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Args {
    pub cli: Option<Cli>,
    pub house: Option<PathBuf>,
    pub bench: Option<BenchScenario>,
    pub role: Role,
    /// `--role` was given (the stored startup role applies only without it; P6.1.1).
    pub role_set: bool,
    pub ha_url: Option<String>,
    /// Offscreen size for `--bench` (default 1920 × 1080).
    pub size: Option<(u32, u32)>,
    /// `--quality low|mobile|medium|high|ultra|auto` for `--bench` (P5.3.2, ADR 0065); default: Auto.
    pub quality: Option<floorlight_render::Quality>,
    /// Extra PEM CA certificates for `wss://` (self-signed Home Assistant).
    pub ca_file: Option<PathBuf>,
    /// Offer the PIN-protected touch editor (move objects, assign entities).
    pub touch_editor: bool,
    /// Import this file (e.g. a Sweet Home 3D `.sh3`) as a new house at start.
    pub import: Option<PathBuf>,
    /// Kiosk mode: imports use the in-app browser on `/media` (P6.3.2 extends it).
    pub kiosk: bool,
    /// The hub port (`hub`, `hub+app`); default 7420.
    pub port: Option<u16>,
    /// `--connect host[:port]` for `--role client` (and `--bench toggle --remote`).
    pub connect: Option<String>,
    /// `--bench toggle --remote`: measure through a hub over loopback TLS (or the hub at
    /// `--connect`).
    pub remote: bool,
    /// `--demo` (P8.0.2): the built-in demo house and source instead of Home Assistant.
    pub demo: bool,
    /// `--gallery` (P8.1.9): the component gallery (runs on the demo).
    pub gallery: bool,
    /// `--gallery-objects` (P8.10.2): the gallery, opened on its Objects page.
    pub gallery_objects: bool,
}

/// Applies the startup role and hub stored in the settings (P6.1.1, decision D3) unless
/// the command line chose a role, a bench or a subcommand.
pub fn apply_startup(args: &mut Args, s: &floorlight_ui::app::settings::DeviceSettings) {
    use floorlight_ui::app::settings::ProcessRole;
    if args.role_set || args.demo || args.bench.is_some() || args.cli.is_some() {
        return;
    }
    let Some(role) = s.startup_role else { return };
    args.role = match role {
        ProcessRole::Standalone | ProcessRole::Web => Role::Standalone,
        ProcessRole::Hub => Role::Hub,
        ProcessRole::HubApp => Role::HubApp,
        ProcessRole::Client => match &s.startup_hub {
            Some(h) => {
                if args.connect.is_none() {
                    args.connect = Some(h.clone());
                }
                Role::Client
            }
            None => {
                tracing::warn!("stored role client has no hub; starting standalone");
                Role::Standalone
            }
        },
    };
}

/// Where a phone reaches the hub's pairing page (P6.6.3): this machine's LAN address for
/// the hub roles, the hub's address for a client. Plain HTTP: a phone has not pinned the
/// hub's certificate yet, and the page works without it.
pub fn pair_base(args: &Args) -> Option<String> {
    let port = args.port.unwrap_or(floorlight_hub::server::HUB_PORT);
    match args.role {
        Role::Hub | Role::HubApp => {
            lan_ip().map(|ip| format!("http://{}", host_port(&ip.to_string(), port)))
        }
        Role::Client => {
            let (host, port) = parse_target(args.connect.as_deref()?).ok()?;
            Some(format!("http://{}", host_port(&host, port)))
        }
        Role::Standalone => None,
    }
}

fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// The address this machine uses toward the LAN: a UDP socket "connected" to a
/// documentation address (no packet is sent) tells the routing table's choice.
pub fn lan_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// The settings' name for a process role.
pub fn process_role(r: Role) -> floorlight_ui::app::settings::ProcessRole {
    use floorlight_ui::app::settings::ProcessRole;
    match r {
        Role::Standalone => ProcessRole::Standalone,
        Role::Hub => ProcessRole::Hub,
        Role::HubApp => ProcessRole::HubApp,
        Role::Client => ProcessRole::Client,
    }
}

/// `ws://` or `wss://`, the only schemes the HA WebSocket API uses.
pub fn validate_ha_url(url: &str) -> Result<(), String> {
    if url.starts_with("ws://") || url.starts_with("wss://") {
        Ok(())
    } else {
        Err(format!(
            "the HA URL must start with ws:// or wss://, got `{url}`"
        ))
    }
}

pub const USAGE: &str = "usage: floorlight [--house <file.ron>] [--ha-url <ws(s)://host:port/api/websocket>] \
[--role standalone|hub|hub+app|client] [--port <n>] [--connect <host[:port]>] [--bench idle|idle-live|orbit|orbit-lit|toggle|startup|ui-anim] [--quality low|mobile|medium|high|ultra|auto] [--remote] [--size <W>x<H>] [--ca-file <ca.pem>] \
[--touch-editor] [--import <file.sh3>] [--kiosk] [--demo] [--gallery] [--gallery-objects]
       floorlight hub pair --role viewer|controller|admin [--port <n>]
       floorlight import <file.ron|file.sh3|bundle.floorlight> [--with-secrets]
       floorlight pair --connect <host[:port]> --code <123456> [--name <device>] [--fingerprint <AB12 CD34 …>]";

/// Parses `1920x1080`.
pub fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s
        .split_once('x')
        .ok_or_else(|| format!("--size must look like 1920x1080, got `{s}`"))?;
    let n = |v: &str| {
        v.parse::<u32>()
            .ok()
            .filter(|&n| (1..=8192).contains(&n))
            .ok_or_else(|| format!("bad size `{s}`"))
    };
    Ok((n(w)?, n(h)?))
}

/// Parses the arguments after the program name.
pub fn parse_args(it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = it.peekable();
    if it.peek().map(String::as_str) == Some("hub") {
        it.next();
        if it.next().as_deref() != Some("pair") {
            return Err(format!("expected `hub pair`\n{USAGE}"));
        }
        return parse_hub_pair(it, args);
    }
    if it.peek().map(String::as_str) == Some("pair") {
        it.next();
        let (mut connect, mut code, mut name, mut fingerprint) = (None, None, None, None);
        while let Some(flag) = it.next() {
            let v = it
                .next()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
            match flag.as_str() {
                "--connect" => connect = Some(v),
                "--code" => code = Some(v),
                "--name" => name = Some(v),
                "--fingerprint" => {
                    fingerprint = Some(
                        floorlight_hub::pairing::parse_fingerprint(&v)
                            .ok_or("--fingerprint must be the 64 hex digits the hub prints")?,
                    );
                }
                other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
            }
        }
        let connect = connect.ok_or_else(|| format!("pair needs --connect\n{USAGE}"))?;
        parse_target(&connect)?;
        args.cli = Some(Cli::Pair {
            connect,
            code: code.ok_or_else(|| format!("pair needs --code\n{USAGE}"))?,
            name,
            fingerprint,
        });
        return Ok(args);
    }
    if it.peek().map(String::as_str) == Some("import") {
        it.next();
        let file = it
            .next()
            .filter(|f| !f.starts_with("--"))
            .ok_or_else(|| format!("import needs a file\n{USAGE}"))?;
        let mut with_secrets = false;
        for flag in it {
            match flag.as_str() {
                "--with-secrets" => with_secrets = true,
                other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
            }
        }
        args.cli = Some(Cli::Import {
            file: PathBuf::from(file),
            with_secrets,
        });
        return Ok(args);
    }
    while let Some(flag) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--house" => args.house = Some(PathBuf::from(value("--house")?)),
            "--ha-url" => {
                let url = value("--ha-url")?;
                validate_ha_url(&url)?;
                args.ha_url = Some(url);
            }
            "--role" => {
                args.role_set = true;
                args.role = match value("--role")?.as_str() {
                    "standalone" => Role::Standalone,
                    "hub" => Role::Hub,
                    "hub+app" => Role::HubApp,
                    "client" => Role::Client,
                    other => {
                        return Err(format!(
                            "unknown role `{other}` (standalone, hub, hub+app or client)"
                        ));
                    }
                }
            }
            "--bench" => {
                args.bench = Some(match value("--bench")?.as_str() {
                    "idle" => BenchScenario::Idle,
                    "idle-live" => BenchScenario::IdleLive,
                    "orbit" => BenchScenario::Orbit,
                    "orbit-lit" => BenchScenario::OrbitLit,
                    "orbit-ultra" => BenchScenario::OrbitUltra,
                    "toggle" => BenchScenario::Toggle,
                    "startup" => BenchScenario::Startup,
                    "ui-anim" => BenchScenario::UiAnim,
                    other => return Err(format!("unknown bench scenario `{other}`")),
                })
            }
            "--ca-file" => args.ca_file = Some(PathBuf::from(value("--ca-file")?)),
            "--size" => args.size = Some(parse_size(&value("--size")?)?),
            "--quality" => {
                let v = value("--quality")?;
                args.quality = Some(floorlight_render::Quality::parse(&v).ok_or_else(|| {
                    format!("unknown quality `{v}` (low, mobile, medium, high, ultra, auto)")
                })?);
            }
            "--touch-editor" => args.touch_editor = true,
            "--import" => args.import = Some(PathBuf::from(value("--import")?)),
            "--kiosk" => args.kiosk = true,
            "--port" => args.port = Some(parse_port(&value("--port")?)?),
            "--connect" => args.connect = Some(value("--connect")?),
            "--remote" => args.remote = true,
            "--demo" => args.demo = true,
            "--gallery" => {
                args.gallery = true;
                args.demo = true;
            }
            "--gallery-objects" => {
                args.gallery = true;
                args.gallery_objects = true;
                args.demo = true;
            }
            "-h" | "--help" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    if args.remote && args.bench != Some(BenchScenario::Toggle) {
        return Err("--remote works with --bench toggle only".into());
    }
    if args.demo && args.role == Role::Client {
        return Err("--demo runs the core itself; it cannot be a client".into());
    }
    if args.demo && (args.house.is_some() || args.import.is_some() || args.ha_url.is_some()) {
        return Err(
            "--demo brings its own house and data; drop --house, --import and --ha-url".into(),
        );
    }
    if args.role == Role::Client && args.connect.is_none() {
        return Err(format!(
            "--role client needs --connect <host[:port]>\n{USAGE}"
        ));
    }
    Ok(args)
}

/// `host[:port]` → host and port (default 7420); `[v6]:port` works too.
pub fn parse_target(s: &str) -> Result<(String, u16), String> {
    let bad = || format!("--connect must look like host or host:port, got `{s}`");
    if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or_else(bad)?;
        let port = match after.strip_prefix(':') {
            Some(p) => parse_port(p)?,
            None if after.is_empty() => floorlight_hub::server::HUB_PORT,
            None => return Err(bad()),
        };
        return Ok((host.into(), port));
    }
    match s.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !host.contains(':') => {
            Ok((host.into(), parse_port(port)?))
        }
        None if !s.is_empty() => Ok((s.into(), floorlight_hub::server::HUB_PORT)),
        _ => Err(bad()),
    }
}

/// `hub pair --role <role> [--port <n>]`.
fn parse_hub_pair(mut it: impl Iterator<Item = String>, mut args: Args) -> Result<Args, String> {
    let mut role = None;
    while let Some(flag) = it.next() {
        let v = it
            .next()
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--role" => {
                role =
                    Some(floorlight_hub::roles::parse(&v).ok_or_else(|| {
                        format!("unknown role `{v}` (viewer, controller, admin)")
                    })?);
            }
            "--port" => args.port = Some(parse_port(&v)?),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    let role = role.ok_or_else(|| format!("hub pair needs --role\n{USAGE}"))?;
    args.cli = Some(Cli::HubPair { role });
    Ok(args)
}

fn parse_port(v: &str) -> Result<u16, String> {
    v.parse::<u16>()
        .ok()
        .filter(|&p| p != 0)
        .ok_or_else(|| format!("--port must be 1–65535, got `{v}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 6 plan, Task 6.6.3: the pairing URL base per role.
    #[test]
    fn pair_base_per_role() {
        let a = |v: &[&str]| parse_args(v.iter().map(|s| (*s).to_owned())).unwrap();
        assert_eq!(pair_base(&a(&[])), None);
        assert_eq!(
            pair_base(&a(&["--role", "client", "--connect", "server212"])).as_deref(),
            Some("http://server212:7420")
        );
        assert_eq!(
            pair_base(&a(&["--role", "client", "--connect", "[fe80::1]:9000"])).as_deref(),
            Some("http://[fe80::1]:9000")
        );
    }

    /// P8.0.2: `--demo` needs no HA, house or stored role, works as hub, not as client.
    #[test]
    fn demo_flag_needs_no_config() {
        use floorlight_ui::app::settings::{DeviceSettings, ProcessRole};
        let a = |v: &[&str]| parse_args(v.iter().map(|s| (*s).to_owned()));
        let mut d = a(&["--demo"]).unwrap();
        assert!(d.demo && d.house.is_none() && d.ha_url.is_none());
        // a stored client role must not turn the demo into a client
        let s = DeviceSettings {
            startup_role: Some(ProcessRole::Client),
            startup_hub: Some("server212:7420".into()),
            ..Default::default()
        };
        apply_startup(&mut d, &s);
        assert_eq!(d.role, Role::Standalone);
        assert_eq!(a(&["--role", "hub", "--demo"]).unwrap().role, Role::Hub);
        assert!(a(&["--demo", "--role", "client", "--connect", "x"]).is_err());
        assert!(a(&["--demo", "--house", "x.ron"]).is_err());
    }

    /// Phase 6 plan, Task 6.1.1 (D3): the stored role applies without `--role`.
    #[test]
    fn stored_startup_role_applies_without_cli_role() {
        use floorlight_ui::app::settings::{DeviceSettings, ProcessRole};
        let mut s = DeviceSettings {
            startup_role: Some(ProcessRole::Client),
            startup_hub: Some("server212:7420".into()),
            ..Default::default()
        };
        let mut a = parse_args(std::iter::empty()).unwrap();
        apply_startup(&mut a, &s);
        assert_eq!(a.role, Role::Client);
        assert_eq!(a.connect.as_deref(), Some("server212:7420"));
        let mut a = parse_args(["--role".to_owned(), "hub".to_owned()].into_iter()).unwrap();
        apply_startup(&mut a, &s);
        assert_eq!(a.role, Role::Hub, "the command line wins");
        s.startup_hub = None;
        let mut a = parse_args(std::iter::empty()).unwrap();
        apply_startup(&mut a, &s);
        assert_eq!(
            a.role,
            Role::Standalone,
            "a client without a hub cannot start"
        );
    }

    #[test]
    fn import_and_kiosk_flags() {
        let a = parse_args(
            ["--import", "/media/usb/home.sh3", "--kiosk"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap();
        assert_eq!(
            a.import.as_deref(),
            Some(std::path::Path::new("/media/usb/home.sh3"))
        );
        assert!(a.kiosk);
        let a = parse_args(std::iter::empty()).unwrap();
        assert!(a.import.is_none() && !a.kiosk);
    }

    #[test]
    fn remote_bench_flag() {
        assert!(parse(&["--bench", "toggle", "--remote"]).unwrap().remote);
        assert!(parse(&["--bench", "orbit", "--remote"]).is_err());
    }

    #[test]
    fn client_role_and_target() {
        let a = parse(&["--role", "client", "--connect", "zima.local"]).unwrap();
        assert_eq!(a.role, Role::Client);
        assert!(!a.role.serves());
        assert!(parse(&["--role", "client"]).is_err(), "needs --connect");
        assert_eq!(parse_target("zima.local"), Ok(("zima.local".into(), 7420)));
        assert_eq!(
            parse_target("192.168.1.5:7500"),
            Ok(("192.168.1.5".into(), 7500))
        );
        assert_eq!(parse_target("[fe80::1]:7421"), Ok(("fe80::1".into(), 7421)));
        assert_eq!(parse_target("[fe80::1]"), Ok(("fe80::1".into(), 7420)));
        assert!(parse_target("").is_err());
        assert!(parse_target("h:0").is_err());
        assert!(parse_target(":7420").is_err());
    }

    #[test]
    fn pair_command() {
        let a = parse(&["pair", "--connect", "zima:7420", "--code", "123456"]).unwrap();
        assert!(
            matches!(a.cli, Some(Cli::Pair { ref connect, fingerprint: None, .. }) if connect == "zima:7420")
        );
        let fp = "AB".repeat(32);
        let a = parse(&[
            "pair",
            "--connect",
            "zima",
            "--code",
            "1",
            "--fingerprint",
            &fp,
        ])
        .unwrap();
        assert!(matches!(
            a.cli,
            Some(Cli::Pair {
                fingerprint: Some([0xab, ..]),
                ..
            })
        ));
        assert!(parse(&["pair", "--code", "1"]).is_err());
        assert!(parse(&["pair", "--connect", "zima"]).is_err());
        assert!(
            parse(&[
                "pair",
                "--connect",
                "zima",
                "--code",
                "1",
                "--fingerprint",
                "x"
            ])
            .is_err()
        );
    }

    #[test]
    fn import_command() {
        let a = parse(&["import", "backup.floorlight", "--with-secrets"]).unwrap();
        assert_eq!(
            a.cli,
            Some(Cli::Import {
                file: PathBuf::from("backup.floorlight"),
                with_secrets: true
            })
        );
        let a = parse(&["import", "home.ron"]).unwrap();
        assert!(matches!(
            a.cli,
            Some(Cli::Import {
                with_secrets: false,
                ..
            })
        ));
        assert!(parse(&["import"]).is_err());
        assert!(parse(&["import", "x.ron", "--force"]).is_err());
    }

    #[test]
    fn hub_pair_command() {
        use floorlight_protocol::Role as R;
        let a = parse(&["hub", "pair", "--role", "viewer"]).unwrap();
        assert_eq!(a.cli, Some(Cli::HubPair { role: R::Viewer }));
        let a = parse(&["hub", "pair", "--port", "7500", "--role", "admin"]).unwrap();
        assert_eq!(a.cli, Some(Cli::HubPair { role: R::Admin }));
        assert_eq!(a.port, Some(7500));
        assert!(parse(&["hub", "pair"]).is_err());
        assert!(parse(&["hub", "pair", "--role", "root"]).is_err());
        assert!(parse(&["hub", "list"]).is_err());
    }

    #[test]
    fn hub_roles_and_port() {
        let a = parse(&["--role", "hub", "--port", "7500"]).unwrap();
        assert_eq!(a.role, Role::Hub);
        assert_eq!(a.port, Some(7500));
        assert!(a.role.serves());
        let a = parse(&["--role", "hub+app"]).unwrap();
        assert_eq!(a.role, Role::HubApp);
        assert!(a.role.serves());
        assert!(!Role::Standalone.serves());
    }

    #[test]
    fn touch_editor_flag() {
        assert!(!parse_args(std::iter::empty()).unwrap().touch_editor);
        let a = parse_args(["--touch-editor"].map(String::from).into_iter()).unwrap();
        assert!(a.touch_editor);
    }

    #[test]
    fn ca_file_flag_and_url_validation() {
        let a = parse_args(
            ["--ca-file", "/etc/ha-ca.pem"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap();
        assert_eq!(a.ca_file, Some(PathBuf::from("/etc/ha-ca.pem")));
        assert!(validate_ha_url("wss://ha.local:8123/api/websocket").is_ok());
        assert!(validate_ha_url("http://ha.local:8123").is_err());
    }

    #[test]
    fn size_flag() {
        let a = parse_args(["--size", "800x600"].map(String::from).into_iter()).unwrap();
        assert_eq!(a.size, Some((800, 600)));
        assert!(parse_args(["--size", "800"].map(String::from).into_iter()).is_err());
        assert!(parse_args(["--size", "0x600"].map(String::from).into_iter()).is_err());
    }

    fn parse(s: &[&str]) -> Result<Args, String> {
        parse_args(s.iter().map(|s| s.to_string()))
    }

    #[test]
    fn empty_is_default() {
        assert_eq!(parse(&[]).unwrap(), Args::default());
    }

    #[test]
    fn all_flags() {
        let a = parse(&[
            "--house",
            "h.ron",
            "--bench",
            "orbit",
            "--role",
            "standalone",
            "--ha-url",
            "wss://ha:8123/api/websocket",
        ])
        .unwrap();
        assert_eq!(a.house, Some(PathBuf::from("h.ron")));
        assert_eq!(a.bench, Some(BenchScenario::Orbit));
        assert_eq!(a.role, Role::Standalone);
        assert_eq!(a.ha_url.as_deref(), Some("wss://ha:8123/api/websocket"));
    }

    #[test]
    fn bench_quality() {
        let a = parse(&["--bench", "orbit", "--quality", "low"]).unwrap();
        assert_eq!(a.quality, Some(floorlight_render::Quality::Low));
        let a = parse(&["--quality", "ultra"]).unwrap();
        assert_eq!(a.quality, Some(floorlight_render::Quality::Ultra));
        assert!(parse(&["--quality", "extreme"]).is_err());
        let a = parse(&["--bench", "orbit-ultra"]).unwrap();
        assert_eq!(a.bench, Some(BenchScenario::OrbitUltra));
        assert_eq!(
            crate::bench::scenario_name(BenchScenario::OrbitUltra),
            "orbit-ultra"
        );
    }

    #[test]
    fn bench_orbit_lit() {
        let a = parse(&["--bench", "orbit-lit"]).unwrap();
        assert_eq!(a.bench, Some(BenchScenario::OrbitLit));
        assert_eq!(
            crate::bench::scenario_name(BenchScenario::OrbitLit),
            "orbit-lit"
        );
    }

    #[test]
    fn parse_args_rejects_unknown_flag() {
        let e = parse(&["--frobnicate"]).unwrap_err();
        assert!(e.contains("--frobnicate") && e.contains("usage"));
    }

    #[test]
    fn rejects_bad_values() {
        assert!(parse(&["--house"]).unwrap_err().contains("needs a value"));
        assert!(parse(&["--bench", "fast"]).is_err());
        assert!(parse(&["--role", "server"]).is_err());
        assert!(parse(&["--port", "0"]).is_err());
        assert!(parse(&["--port", "70000"]).is_err());
        assert!(parse(&["--ha-url", "http://ha"]).is_err());
    }

    /// P8.10.2: `--gallery-objects` opens the gallery on its Objects page.
    #[test]
    fn gallery_objects_flag() {
        let a = parse_args(["--gallery-objects".to_string()].into_iter()).unwrap();
        assert!(a.gallery && a.gallery_objects && a.demo);
        let a = parse_args(["--gallery".to_string()].into_iter()).unwrap();
        assert!(a.gallery && !a.gallery_objects);
    }
}
