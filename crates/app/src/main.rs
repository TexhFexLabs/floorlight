//! floorlight native binary: roles, event loop, I/O thread, config.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use floorlight_app::args::{Cli, Role, parse_args, validate_ha_url};
use floorlight_app::bench::{BenchTiming, BenchWaker, run_bench};
use floorlight_app::credentials::load_credentials;
use floorlight_app::io_thread::{HubListen, IoConfig, IoThread, IoWake};
use floorlight_app::paths::Paths;
use floorlight_app::shell::{self, ProxyWaker, Scene, UiState, UserEvent};
use floorlight_app::state::AppState;
use floorlight_core::{IN_PROC_CAPACITY, in_proc_pair};
use floorlight_protocol::{ClientMsg, PROTOCOL_VERSION};
use floorlight_render::OrbitCamera;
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
    let level = match std::env::var("FLOORLIGHT_LOG").as_deref() {
        Ok("trace") => tracing::Level::TRACE,
        Ok("debug") => tracing::Level::DEBUG,
        Ok("warn") => tracing::Level::WARN,
        Ok("error") => tracing::Level::ERROR,
        _ => tracing::Level::INFO,
    };
    tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .init();
}

fn run(start: Instant) -> Result<(), String> {
    let args = parse_args(std::env::args().skip(1))?;
    let paths = Paths::resolve().map_err(|e| e.to_string())?;
    if let Some(Cli::HubPair { role }) = args.cli {
        return floorlight_app::hub_cli::request_code(&paths.hub_dir(), args.port, role);
    }
    if args.role == Role::Hub {
        return run_headless_hub(&args, &paths);
    }

    // `--import <file>`: a new, unsaved house from another format, opened in the editor
    let (house, house_path) = match &args.import {
        Some(src) => {
            let imp = floorlight_app::import::import_file(src)
                .map_err(|e| format!("cannot import {}: {e}", src.display()))?;
            tracing::info!(report = ?imp.report, "house imported");
            (
                imp.house,
                floorlight_app::import::new_house_path(&paths.houses_dir, src),
            )
        }
        None => {
            let path = args
                .house
                .clone()
                .unwrap_or_else(|| paths.houses_dir.join("home.ron"));
            let house = floorlight_house::io::load_with_backup(&path, &paths.backups_dir)
                .map_err(|e| format!("cannot load house {}: {e}", path.display()))?;
            (house, path)
        }
    };
    let geometry = floorlight_house::build_geometry(&house)
        .map_err(|e| format!("cannot build house geometry: {e}"))?;
    let bounds = floorlight_app::state::bounds_or_default(&house);

    let ha_url = args
        .ha_url
        .clone()
        .or_else(|| std::env::var("FLOORLIGHT_HA_URL").ok());
    if let Some(url) = &ha_url {
        validate_ha_url(url)?;
    }
    let ca_file = args
        .ca_file
        .clone()
        .or_else(|| std::env::var_os("FLOORLIGHT_CA_FILE").map(PathBuf::from));
    let role = args.role;
    let port = args.port;
    let start_io = |server, wake| -> Result<Option<IoThread>, String> {
        let Some(ha_url) = ha_url.clone() else {
            if role.serves() {
                return Err("--role hub+app needs --ha-url for now".into());
            }
            tracing::warn!("no --ha-url given; running without Home Assistant");
            return Ok(None);
        };
        let cfg = io_config(ha_url, ca_file.clone(), &paths)?;
        let hub = if role.serves() {
            Some(bind_hub(port, &paths)?)
        } else {
            None
        };
        IoThread::spawn_with(cfg, Some(server), hub, wake)
            .map(Some)
            .map_err(|e| e.to_string())
    };
    let mut state = AppState::new(OrbitCamera::framing(bounds));
    // start at the ground floor's home view, if the house has one
    if let Some(pose) = floorlight_app::state::home_pose(&house, 0) {
        state.camera.set_pose(pose);
    }
    state.bind_house(&house);

    if let Some(scenario) = args.bench {
        let wake = IoWake::new();
        let waker = BenchWaker::new();
        let (server, client) = in_proc_pair(wake.clone(), waker.clone(), IN_PROC_CAPACITY);
        let _io = start_io(server, wake)?;
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .map_err(|e| e.to_string())?;
        let report = run_bench(
            scenario,
            args.size.unwrap_or((1920, 1080)),
            &house,
            &geometry,
            &mut state,
            &client,
            &waker,
            start,
            BenchTiming::default(),
        )?;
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
    let _io = start_io(server, wake)?;
    shell::run(
        event_loop,
        state,
        client,
        Scene {
            house,
            geometry,
            path: house_path.clone(),
            backups: paths.backups_dir.clone(),
        },
        {
            let mut ui = UiState::new(I18n::new(ui_language()));
            ui.touch_editor = args.touch_editor;
            ui.hub = args.role.serves();
            ui.kiosk = args.kiosk;
            ui.start_in_editor = args.import.is_some();
            ui.config_path = paths.config_file();
            ui
        },
        start,
    )
}

fn io_config(ha_url: String, ca_file: Option<PathBuf>, paths: &Paths) -> Result<IoConfig, String> {
    let creds_path = std::env::var_os("FLOORLIGHT_CREDENTIALS")
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.credentials_file());
    let creds = load_credentials(&creds_path).map_err(|e| e.to_string())?;
    Ok(IoConfig {
        ha_url,
        token: creds.ha_token,
        ca_file,
    })
}

/// Binds the hub port on every interface (the hub serves the home network), loads the
/// paired devices and writes a fresh CLI secret. On the first start it prints a one-time
/// admin pairing code.
fn bind_hub(port: Option<u16>, paths: &Paths) -> Result<HubListen, String> {
    let port = port.unwrap_or(floorlight_hub::server::HUB_PORT);
    let hub_dir = paths.hub_dir();
    let mut registry = floorlight_hub::registry::Registry::open(hub_dir.join("devices.toml"))
        .map_err(|e| e.to_string())?;
    let cli_secret = floorlight_app::hub_cli::write_secret(&hub_dir)?;
    let cert =
        floorlight_hub::server::HubCert::load_or_create(&hub_dir).map_err(|e| e.to_string())?;
    let fingerprint = cert.fingerprint();
    let listener = std::net::TcpListener::bind(("0.0.0.0", port))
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
    })
}

/// `--role hub`: the core and the hub server, no window. Runs until the process is
/// stopped (Ctrl-C or the service manager).
fn run_headless_hub(args: &floorlight_app::args::Args, paths: &Paths) -> Result<(), String> {
    let ha_url = args
        .ha_url
        .clone()
        .or_else(|| std::env::var("FLOORLIGHT_HA_URL").ok())
        .ok_or("--role hub needs --ha-url for now")?;
    validate_ha_url(&ha_url)?;
    let ca_file = args
        .ca_file
        .clone()
        .or_else(|| std::env::var_os("FLOORLIGHT_CA_FILE").map(PathBuf::from));
    let cfg = io_config(ha_url, ca_file, paths)?;
    let hub = bind_hub(args.port, paths)?;
    let io =
        IoThread::spawn_with(cfg, None, Some(hub), IoWake::new()).map_err(|e| e.to_string())?;
    io.join();
    Ok(())
}

/// The UI language: `FLOORLIGHT_LANG`, else the POSIX locale (`LC_ALL`, `LC_MESSAGES`,
/// `LANG`), else English. A settings override arrives with P6.1.1.
fn ui_language() -> &'static str {
    ["FLOORLIGHT_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .map_or("en", |v| language_from_locale(&v))
}
