//! floorlight native binary: roles, event loop, I/O thread, config.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use floorlight_app::args::{Cli, Role, parse_args, validate_ha_url};
use floorlight_app::bench::{BenchTiming, BenchWaker, run_bench};
use floorlight_app::config::{HubConfig, split_settings};
use floorlight_app::credentials::load_credentials;
use floorlight_app::house_host::HouseHost;
use floorlight_app::io_thread::{HostFiles, HubListen, IoConfig, IoParts, IoThread, IoWake};
use floorlight_app::paths::Paths;
use floorlight_app::shell::{self, NativeOptions, PairingFlow, ProxyWaker, UserEvent};
use floorlight_core::{IN_PROC_CAPACITY, in_proc_pair};
use floorlight_protocol::{ClientMsg, PROTOCOL_VERSION};
use floorlight_render::OrbitCamera;
use floorlight_ui::app::state::AppState;
use floorlight_ui::app::{Scene, UiState};
use floorlight_ui::{I18n, language_from_locale};
use winit::event_loop::EventLoop;

fn main() -> ExitCode {
    let start = Instant::now();
    init_logging();
    match run(start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("floorlight: {e}");
            ExitCode::FAILURE
        }
    }
}

fn init_logging() {
    // the add-on's configuration tab sets the level when FLOORLIGHT_LOG is not set (P8.13.1)
    let level = std::env::var("FLOORLIGHT_LOG")
        .ok()
        .or_else(|| floorlight_app::addon::AddonEnv::from_env().map(|a| a.options.log_level));
    let level = match level.as_deref() {
        Some("trace") => tracing::Level::TRACE,
        Some("debug") => tracing::Level::DEBUG,
        Some("warn" | "warning") => tracing::Level::WARN,
        Some("error") => tracing::Level::ERROR,
        _ => tracing::Level::INFO,
    };
    tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .init();
}

fn run(start: Instant) -> Result<(), String> {
    let mut args = parse_args(std::env::args().skip(1))?;
    // the Home Assistant add-on (P8.13.1, ADR 0048): a headless hub with its files in /data
    let addon = floorlight_app::addon::AddonEnv::from_env();
    let paths = match &addon {
        Some(a) => a.paths(),
        None => Paths::resolve().map_err(|e| e.to_string())?,
    };
    // per-device settings (P6.1.1): the stored startup role, language and more
    let device = floorlight_app::config::DeviceConfig::load(&paths.config_file())
        .map(|c| c.device_settings())
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "cannot read config.toml; using defaults");
            Default::default()
        });
    floorlight_app::args::apply_startup(&mut args, &device);
    if let Some(a) = &addon {
        tracing::info!("running as the Home Assistant add-on");
        args.role = Role::Hub;
        // "Show in sidebar" on by default, once (F9)
        a.spawn_sidebar_panel();
    }
    floorlight_app::secret_store::set_prefer_keyring(device.keyring);
    let language = device
        .language
        .as_deref()
        .and_then(|l| {
            floorlight_ui::i18n::LANGUAGES
                .iter()
                .copied()
                .find(|x| *x == l)
        })
        .unwrap_or_else(ui_language);
    match &args.cli {
        Some(Cli::HubPair { role }) => {
            return floorlight_app::hub_cli::request_code(&paths.hub_dir(), args.port, *role);
        }
        Some(Cli::Pair {
            connect,
            code,
            name,
            fingerprint,
        }) => {
            let (host, port) = floorlight_app::args::parse_target(connect)?;
            let target = floorlight_app::hub_client::HubTarget { host, port };
            let name = name.clone().unwrap_or_else(device_name);
            let role = floorlight_app::hub_client::pair_headless(
                &target,
                code,
                &name,
                *fingerprint,
                |shown| {
                    use std::io::Write;
                    println!("hub certificate {shown}");
                    print!("Does this match the line the hub printed next to the code? [y/N] ");
                    let _ = std::io::stdout().flush();
                    let mut answer = String::new();
                    std::io::stdin().read_line(&mut answer).is_ok()
                        && matches!(answer.trim(), "y" | "Y" | "yes" | "j" | "ja")
                },
                &credentials_path(&paths),
            )?;
            println!(
                "paired with {} as {}; start with `floorlight --role client --connect {connect}`",
                target.address(),
                floorlight_hub::roles::name(role)
            );
            return Ok(());
        }
        Some(Cli::Import { file, with_secrets }) => {
            let hub_cfg = HubConfig::load(&paths.hub_config_file()).map_err(|e| e.to_string())?;
            let houses = hub_cfg
                .houses_dir
                .clone()
                .unwrap_or_else(|| paths.houses_dir.clone());
            let credentials = credentials_path(&paths);
            let hub_toml = paths.hub_config_file();
            let hub_dir = paths.hub_dir();
            let report = floorlight_app::import::import_cli(
                file,
                *with_secrets,
                &floorlight_app::import::ImportTargets {
                    houses_dir: &houses,
                    config_dir: &paths.config_dir,
                    hub_dir: &hub_dir,
                    credentials: &credentials,
                    hub_toml: &hub_toml,
                },
            )?;
            for line in report {
                println!("{line}");
            }
            return Ok(());
        }
        None => {}
    }
    if args.role == Role::Client {
        return run_client(&args, &paths, language, start);
    }
    // `--demo` (P8.0.2): its own house, hub.toml, devices and settings below the cache dir
    let paths = if args.demo {
        let demo = floorlight_app::demo::paths(&paths);
        floorlight_app::demo::prepare(&demo)?;
        tracing::info!(dir = %demo.config_dir.display(), "demo mode");
        demo
    } else {
        paths
    };
    // hub-wide settings live in hub.toml on the core host (P3.1.5)
    let unix_s = floorlight_app::hub_cli::unix_ms() / 1000;
    split_settings(&paths.config_file(), &paths.hub_config_file(), unix_s)
        .map_err(|e| e.to_string())?;
    let hub_cfg = HubConfig::load(&paths.hub_config_file()).map_err(|e| e.to_string())?;
    if args.role == Role::Hub {
        return run_headless_hub(&args, &paths, hub_cfg, addon.as_ref());
    }

    // the core host owns the house file (plan D2) and holds the lock that keeps
    // `floorlight import` from writing under it (review N4) until the process ends
    let _core_lock = floorlight_app::import::hold_hub_lock(&paths.hub_dir())?;
    // the UI starts from the same document
    let host = open_house(&args, &paths, &hub_cfg)?;
    let house = host.house().clone();
    let house_path = host.path().to_path_buf();
    let house_rev = host.rev();
    let geometry = floorlight_house::build_geometry(&house)
        .map_err(|e| format!("cannot build house geometry: {e}"))?;
    let bounds = floorlight_ui::app::state::bounds_or_default(&house);
    let cfg = ha_or_demo(&args, &paths, &hub_cfg, None)?;
    let role = args.role;
    let demo = args.demo;
    let start_io = |server, wake, house| -> Result<IoThread, String> {
        let hub = if role.serves() {
            // `_core_lock` above already holds hub/lock
            Some(bind_hub(&args, &paths, &hub_cfg, None, None)?)
        } else {
            None
        };
        let parts = IoParts {
            local: Some(server),
            hub,
            house: Some(house),
            settings: Some(host_files(&paths, hub_cfg.clone())),
            demo: demo.then(|| floorlight_app::demo::source(floorlight_app::hub_cli::unix_ms())),
        };
        IoThread::spawn_with(cfg.clone(), parts, wake).map_err(|e| e.to_string())
    };
    let mut state = AppState::new(OrbitCamera::framing(bounds));
    // start at the ground floor's home view, if the house has one
    if let Some(pose) = floorlight_ui::app::state::home_pose(&house, 0) {
        state.camera.set_home_pose(pose);
    }

    if let Some(scenario) = args.bench {
        let wake = IoWake::new();
        let waker = BenchWaker::new();
        let (server, client) = in_proc_pair(wake.clone(), waker.clone(), IN_PROC_CAPACITY);
        // `--remote`: the same toggle through a hub over TLS (P3.2.1)
        let _io: Box<dyn std::any::Any> = if args.remote {
            remote_bench_link(&args, &paths, cfg.clone(), host, server, wake)?
        } else {
            Box::new(start_io(server, wake, host)?)
        };
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .map_err(|e| e.to_string())?;
        let mut report = run_bench(
            scenario,
            args.size.unwrap_or((1920, 1080)),
            &house,
            &geometry,
            &mut state,
            &client,
            &waker,
            start,
            BenchTiming {
                quality: args.quality.unwrap_or_default(),
                ..BenchTiming::default()
            },
        )?;
        if args.remote {
            report.scenario = "toggle-remote".into();
        }
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        match std::env::var_os("FLOORLIGHT_BENCH_OUT") {
            Some(path) => std::fs::write(&path, json)
                .map_err(|e| format!("cannot write {}: {e}", PathBuf::from(&path).display()))?,
            None => println!("{json}"),
        }
        return Ok(());
    }

    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("cannot start the event loop: {e}"))?;
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(
        wake.clone(),
        ProxyWaker::new(event_loop.create_proxy()),
        IN_PROC_CAPACITY,
    );
    let _io = start_io(server, wake, host)?;
    shell::run(
        event_loop,
        state,
        client,
        Scene {
            house,
            geometry,
            rev: house_rev,
        },
        {
            let mut ui = UiState::new(I18n::new(language));
            ui.touch_editor = args.touch_editor;
            ui.hub = args.role.serves();
            ui.kiosk = args.kiosk;
            ui.start_in_editor = args.import.is_some();
            if args.gallery {
                let mut g = floorlight_ui::ds::gallery::Gallery::default();
                if args.gallery_objects {
                    g.set_page(floorlight_ui::ds::gallery::GalleryPage::Objects);
                }
                ui.gallery = Some(g);
            }
            ui
        },
        NativeOptions {
            house_path,
            config_path: paths.config_file(),
            kiosk: args.kiosk,
            window_size: args.size,
            pairing: None,
            process: process_info(&args),
        },
        start,
    )
}

/// `--role client --connect host[:port]` (P3.2.1): the UI with a pinned link to a hub.
/// The house and every state come from the hub; the first run pairs.
fn run_client(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    language: &'static str,
    start: Instant,
) -> Result<(), String> {
    use floorlight_app::credentials::{HubCredentials, load_hub, save_hub};
    use floorlight_app::hub_client::{self, HubLink, HubTarget, LinkConfig};
    let connect = args
        .connect
        .as_deref()
        .ok_or("--role client needs --connect")?;
    let (host, port) = floorlight_app::args::parse_target(connect)?;
    let target = HubTarget { host, port };
    let address = target.address();
    let creds_path = credentials_path(paths);
    let stored = load_hub(&creds_path, &address).map_err(|e| e.to_string())?;

    // an empty house until the hub sends its own (rev 0 = not known yet)
    let house = floorlight_house::House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: floorlight_house::model::SCHEMA_VERSION,
        name: String::new(),
        north_deg: 0.0,
        units: Default::default(),
        floors: Vec::new(),
        views: Vec::new(),
        triggers: Vec::new(),
    };
    let geometry = floorlight_house::build_geometry(&house)
        .map_err(|e| format!("cannot build house geometry: {e}"))?;
    let state = AppState::new(OrbitCamera::framing(
        floorlight_ui::app::state::bounds_or_default(&house),
    ));
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("cannot start the event loop: {e}"))?;
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(
        wake.clone(),
        ProxyWaker::new(event_loop.create_proxy()),
        IN_PROC_CAPACITY,
    );
    let mut ui = UiState::new(I18n::new(language));
    ui.touch_editor = args.touch_editor;
    ui.kiosk = args.kiosk;
    let mut pairing = None;
    // admin devices manage the hub from here too; the hub checks every message's role
    ui.hub = true;
    let _link = match stored {
        Some(c) => Some(HubLink::spawn(
            LinkConfig {
                target: target.clone(),
                token: c.token,
                fingerprint: c.fingerprint,
            },
            server,
            wake,
        )?),
        None => {
            let fingerprint = hub_client::probe_fingerprint(&target)?;
            tracing::info!(
                certificate = %floorlight_hub::pairing::format_fingerprint(&fingerprint),
                "not paired with {address} yet"
            );
            let pair_target = target.clone();
            let link_target = target.clone();
            let link_address = address.clone();
            pairing = Some(PairingFlow {
                panel: floorlight_ui::panels::pairing::PairingPanel::new(&device_name()),
                address: address.clone(),
                fingerprint,
                pair: std::sync::Arc::new(move |code, name| {
                    hub_client::pair(&pair_target, fingerprint, &code, &name)
                }),
                proxy: event_loop.create_proxy(),
                start: Some(Box::new(move |res| {
                    save_hub(
                        &creds_path,
                        &HubCredentials {
                            address: link_address,
                            token: res.token.to_string(),
                            fingerprint,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    let link = HubLink::spawn(
                        LinkConfig {
                            target: link_target,
                            token: res.token.to_string(),
                            fingerprint,
                        },
                        server,
                        wake,
                    )?;
                    Ok(Box::new(link) as Box<dyn std::any::Any>)
                })),
                guard: None,
                request: None,
            });
            None
        }
    };
    shell::run(
        event_loop,
        state,
        client,
        Scene {
            house,
            geometry,
            rev: 0,
        },
        ui,
        NativeOptions {
            house_path: paths.houses_dir.join("hub.ron"),
            config_path: paths.config_file(),
            kiosk: args.kiosk,
            window_size: args.size,
            pairing,
            process: process_info(args),
        },
        start,
    )
}

/// The bench's link to a hub: the paired hub at `--connect`, or a hub with this core
/// started on loopback TLS in this process (the in-process hub pairs a fresh device).
fn remote_bench_link(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    cfg: IoConfig,
    house: HouseHost,
    server: floorlight_core::ServerEnd,
    wake: std::sync::Arc<IoWake>,
) -> Result<Box<dyn std::any::Any>, String> {
    use floorlight_app::hub_client::{self, HubLink, HubTarget, LinkConfig};
    if let Some(connect) = &args.connect {
        let (host, port) = floorlight_app::args::parse_target(connect)?;
        let target = HubTarget { host, port };
        let c = floorlight_app::credentials::load_hub(&credentials_path(paths), &target.address())
            .map_err(|e| e.to_string())?
            .ok_or("not paired with that hub: run `floorlight --role client --connect …` once")?;
        let link = HubLink::spawn(
            LinkConfig {
                target,
                token: c.token,
                fingerprint: c.fingerprint,
            },
            server,
            wake,
        )?;
        return Ok(Box::new(link));
    }
    let dir = std::env::temp_dir().join(format!("floorlight-bench-hub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cert = floorlight_hub::server::HubCert::load_or_create(&dir).map_err(|e| e.to_string())?;
    let fingerprint = cert.fingerprint();
    let mut registry = floorlight_hub::registry::Registry::open(dir.join("devices.toml"))
        .map_err(|e| e.to_string())?;
    let code = registry.issue(
        floorlight_protocol::Role::Controller,
        floorlight_app::hub_cli::unix_ms(),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let hub = IoThread::spawn_with(
        cfg,
        IoParts {
            local: None,
            hub: Some(HubListen {
                listener,
                registry,
                cli_secret: String::new(),
                tls: Some(cert),
                lock: None,
                ingress: None,
            }),
            house: Some(house),
            settings: None,
            demo: None,
        },
        IoWake::new(),
    )
    .map_err(|e| e.to_string())?;
    let target = HubTarget {
        host: "127.0.0.1".into(),
        port,
    };
    let res = hub_client::pair(&target, fingerprint, &code.code, "bench")?;
    let link = HubLink::spawn(
        LinkConfig {
            target,
            token: res.token.to_string(),
            fingerprint,
        },
        server,
        wake,
    )?;
    // the link stops before the hub
    Ok(Box::new((link, hub, TempDir(dir))))
}

/// Removes a directory when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A default name for the device list: the host name, else "floorlight".
fn device_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "floorlight".into())
}

/// The house this core host serves: `--import <file>` (a new, unsaved house from another
/// format, saved next to the others), else `--house`, else `houses/home.ron`.
fn open_house(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    hub: &HubConfig,
) -> Result<HouseHost, String> {
    let houses_dir = hub
        .houses_dir
        .clone()
        .unwrap_or_else(|| paths.houses_dir.clone());
    match &args.import {
        Some(src) => {
            let imp = floorlight_app::import::import_file(src)
                .map_err(|e| format!("cannot import {}: {e}", src.display()))?;
            tracing::info!(report = ?imp.report, "house imported");
            let path = floorlight_app::import::new_house_path(&houses_dir, src);
            Ok(HouseHost::with_house(&path, &paths.backups_dir, imp.house))
        }
        // an explicit `--house` must exist (a typo must not start an empty house)
        None => match &args.house {
            Some(path) => HouseHost::open(path, &paths.backups_dir),
            None => {
                let path = hub
                    .house
                    .clone()
                    .unwrap_or_else(|| houses_dir.join("home.ron"));
                HouseHost::open_or_new(&path, &paths.backups_dir)
            }
        },
    }
}

/// No Home Assistant in the demo (P8.0.2), else [`ha_config`].
fn ha_or_demo(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    hub: &HubConfig,
    addon: Option<&floorlight_app::addon::AddonEnv>,
) -> Result<IoConfig, String> {
    if args.demo {
        return Ok(IoConfig::without_ha());
    }
    if let Some(a) = addon {
        return Ok(a.io_config());
    }
    ha_config(args, paths, hub)
}

/// The Home Assistant connection from `--ha-url` (or `FLOORLIGHT_HA_URL`) and
/// `credentials.toml`; without a URL the core runs without Home Assistant.
fn ha_config(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    hub: &HubConfig,
) -> Result<IoConfig, String> {
    let ha_url = args
        .ha_url
        .clone()
        .or_else(|| std::env::var("FLOORLIGHT_HA_URL").ok())
        .or_else(|| hub.ha_url.clone());
    let Some(ha_url) = ha_url else {
        tracing::warn!("no --ha-url given; running without Home Assistant");
        return Ok(IoConfig::without_ha());
    };
    validate_ha_url(&ha_url)?;
    let ca_file = args
        .ca_file
        .clone()
        .or_else(|| std::env::var_os("FLOORLIGHT_CA_FILE").map(PathBuf::from));
    io_config(ha_url, ca_file, paths)
}

/// `credentials.toml`, or `FLOORLIGHT_CREDENTIALS`.
fn credentials_path(paths: &Paths) -> PathBuf {
    std::env::var_os("FLOORLIGHT_CREDENTIALS")
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.credentials_file())
}

fn host_files(paths: &Paths, hub: HubConfig) -> HostFiles {
    HostFiles {
        hub_toml: paths.hub_config_file(),
        hub,
        credentials: credentials_path(paths),
    }
}

fn io_config(ha_url: String, ca_file: Option<PathBuf>, paths: &Paths) -> Result<IoConfig, String> {
    let creds = load_credentials(&credentials_path(paths)).map_err(|e| e.to_string())?;
    Ok(IoConfig {
        ha_url,
        token: creds.ha_token,
        refresh: creds.ha_refresh,
        ca_file,
    })
}

/// Binds the hub port on every interface (the hub serves the home network), loads the
/// paired devices and writes a fresh CLI secret. On the first start it prints a one-time
/// admin pairing code.
fn bind_hub(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    hub: &HubConfig,
    lock: Option<std::fs::File>,
    addon: Option<&floorlight_app::addon::AddonEnv>,
) -> Result<HubListen, String> {
    let bind_addr = addon.map_or("0.0.0.0", floorlight_app::addon::AddonEnv::hub_bind_addr);
    // the add-on's ingress port, open to the Supervisor proxy only (P8.13.2)
    let ingress = match addon {
        Some(a) => Some(floorlight_app::io_thread::IngressListen {
            listener: std::net::TcpListener::bind(("0.0.0.0", a.ingress_port)).map_err(|e| {
                format!("cannot listen on the ingress port {}: {e}", a.ingress_port)
            })?,
            proxy: floorlight_hub::server::SUPERVISOR_PROXY,
            admin_users: a.options.admin_users.clone(),
        }),
        None => None,
    };
    let port = args
        .port
        .or(hub.port)
        .unwrap_or(floorlight_hub::server::HUB_PORT);
    let hub_dir = paths.hub_dir();
    let mut registry = floorlight_hub::registry::Registry::open(hub_dir.join("devices.toml"))
        .map_err(|e| e.to_string())?;
    let cli_secret = floorlight_app::hub_cli::write_secret(&hub_dir)?;
    let cert = match (&hub.tls_cert, &hub.tls_key) {
        (Some(c), Some(k)) => floorlight_hub::server::HubCert::user_cert(c, k),
        _ => floorlight_hub::server::HubCert::load_or_create(&hub_dir),
    }
    .map_err(|e| e.to_string())?;
    let fingerprint = cert.fingerprint();
    let listener = std::net::TcpListener::bind((bind_addr, port))
        .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    tracing::info!(
        port,
        certificate = %floorlight_hub::pairing::format_fingerprint(&fingerprint),
        "hub listening"
    );
    if registry.is_empty() {
        let code = registry.issue(
            floorlight_protocol::Role::Admin,
            floorlight_app::hub_cli::unix_ms(),
        );
        let line = floorlight_app::hub_cli::code_line(&code.code, code.role, Some(&fingerprint));
        println!("{line}");
        tracing::info!("{line}");
    }
    Ok(HubListen {
        listener,
        registry,
        cli_secret,
        tls: Some(cert),
        lock,
        ingress,
    })
}

/// `--role hub`: the core and the hub server, no window. Runs until the process is
/// stopped (Ctrl-C or the service manager).
fn run_headless_hub(
    args: &floorlight_app::args::Args,
    paths: &Paths,
    hub_cfg: HubConfig,
    addon: Option<&floorlight_app::addon::AddonEnv>,
) -> Result<(), String> {
    // before the hub listens: a stop that arrives early still ends cleanly
    exit_on_stop_signal();
    let house = open_house(args, paths, &hub_cfg)?;
    let cfg = ha_or_demo(args, paths, &hub_cfg, addon)?;
    let parts = IoParts {
        local: None,
        hub: Some(bind_hub(
            args,
            paths,
            &hub_cfg,
            Some(floorlight_app::import::hold_hub_lock(&paths.hub_dir())?),
            addon,
        )?),
        house: Some(house),
        settings: Some(host_files(paths, hub_cfg)),
        demo: args
            .demo
            .then(|| floorlight_app::demo::source(floorlight_app::hub_cli::unix_ms())),
    };
    let io = IoThread::spawn_with(cfg, parts, IoWake::new()).map_err(|e| e.to_string())?;
    io.join();
    Ok(())
}

/// Ends the process with code 0 on SIGTERM or SIGINT. In the add-on container the hub is
/// PID 1, which ignores SIGTERM without a handler, so the Supervisor killed it after 10 s
/// on every stop and update (exit 137). Everything the hub stores is written when it
/// changes, so nothing is left to flush. Returns once the handlers are installed.
fn exit_on_stop_signal() {
    #[cfg(unix)]
    {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || {
                use tokio::signal::unix::{SignalKind, signal};
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .build()
                else {
                    return;
                };
                rt.block_on(async {
                    let (Ok(mut term), Ok(mut int)) = (
                        signal(SignalKind::terminate()),
                        signal(SignalKind::interrupt()),
                    ) else {
                        return;
                    };
                    let _ = ready_tx.send(());
                    tokio::select! {
                        _ = term.recv() => {}
                        _ = int.recv() => {}
                    }
                    tracing::info!("stop signal; the hub ends");
                    std::process::exit(0);
                });
            })
            .ok();
        // the handlers are in place (or could not be installed) before the hub listens
        let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(2));
    }
}

/// What the settings show about this process (P6.1.1, P8.3.3).
fn process_info(args: &floorlight_app::args::Args) -> floorlight_ui::app::settings::ProcessInfo {
    floorlight_ui::app::settings::ProcessInfo {
        role: floorlight_app::args::process_role(args.role),
        hub: args.connect.clone(),
        version: env!("CARGO_PKG_VERSION"),
        restart_supported: args.bench.is_none(),
        system_language: ui_language(),
        keyring: floorlight_app::secret_store::KEYRING_BUILT,
        pair_base: floorlight_app::args::pair_base(args),
        hostname: system_hostname(),
    }
}

/// Hostname fallback for `DeviceSettings.device_name` (P8.3.3, D22).
fn system_hostname() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/etc/hostname") {
            let s = s.trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "floorlight".into()
}

/// The system's UI language: `FLOORLIGHT_LANG`, else the POSIX locale (`LC_ALL`,
/// `LC_MESSAGES`, `LANG`), else English. The settings' language overrides it (P6.1.1).
fn ui_language() -> &'static str {
    ["FLOORLIGHT_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .map_or("en", |v| language_from_locale(&v))
}
