//! A hub on loopback with the mock HA and one paired device per role (P3.1.x tests).

#![allow(dead_code)]

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_app::house_host::HouseHost;
use floorlight_app::io_thread::{HostFiles, HubListen, IoConfig, IoParts, IoThread, IoWake};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_hub::registry::Registry;
use floorlight_hub::server::HubCert;
use floorlight_protocol::{PairRequest, PairResponse, Role, ServerMsg};
use floorlight_testkit::{MockEntity, MockHa, MockHaHandle, MockHubClient, Scenario};

pub const SECRET: &str = "test-cli-secret";

pub const MINIMAL: &str = include_str!("../../../../examples/houses/minimal.ron");

pub struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

/// The pairing proof of a native client over plain HTTP, where no certificate is seen
/// (the hub checks it against the all-zero fingerprint; review M10).
pub fn plain_proof(code: &str) -> [u8; 32] {
    floorlight_hub::pairing::fp_proof(code, &[0; 32])
}

pub fn mock() -> MockHaHandle {
    MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        ..Scenario::default()
    })
}

pub struct TestHub {
    pub io: Option<IoThread>,
    /// The hub certificate (TLS and plain HTTP share the port).
    pub fingerprint: [u8; 32],
    ha_url: String,
    ha_token: String,
    /// `host:port`
    pub addr: String,
    pub url: String,
    pub dir: PathBuf,
    /// The hub's house file.
    pub house_file: PathBuf,
    pub viewer: PairResponse,
    pub controller: PairResponse,
    pub admin: PairResponse,
    /// The in-process UI, if started with one (`hub+app`).
    pub local: Option<ClientEnd>,
}

impl Drop for TestHub {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("fl-hubtest-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// Starts a hub (optionally with a local UI) and pairs a viewer, a controller and an admin.
pub fn start(mock: &MockHaHandle, with_ui: bool) -> TestHub {
    start_with_ha(&mock.url, mock.token(), with_ui)
}

/// Like [`start`], with `hub.toml` settings and a `credentials.toml` text (P7.8.2).
#[allow(dead_code)]
pub fn start_with_config(mock: &MockHaHandle, hub: HubConfig, credentials: &str) -> TestHub {
    start_inner(
        &mock.url,
        mock.token(),
        false,
        hub,
        credentials,
        false,
        None,
    )
}

/// Like [`start`], with any Home Assistant URL (for example one that never answers).
pub fn start_with_ha(ha_url: &str, ha_token: &str, with_ui: bool) -> TestHub {
    start_inner(
        ha_url,
        ha_token,
        with_ui,
        HubConfig::default(),
        "",
        false,
        None,
    )
}

/// A hub running the demo (P8.0.2) instead of Home Assistant, with its house.
#[allow(dead_code)]
pub fn start_demo(with_ui: bool) -> TestHub {
    start_inner(
        "",
        "",
        with_ui,
        HubConfig {
            dashboards: floorlight_sources::demo::dashboards(),
            ..HubConfig::default()
        },
        "",
        true,
        None,
    )
}

/// The Home Assistant add-on (P8.13.2): a hub with an ingress listener on loopback that
/// trusts loopback as the Supervisor proxy. Returns the hub and the ingress `host:port`.
#[allow(dead_code)]
pub fn start_addon(mock: &MockHaHandle, admin_users: &[&str]) -> (TestHub, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let ingress = floorlight_app::io_thread::IngressListen {
        listener,
        proxy: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        admin_users: admin_users.iter().map(|s| (*s).to_owned()).collect(),
    };
    let hub = start_inner(
        &mock.url,
        mock.token(),
        false,
        HubConfig::default(),
        "",
        false,
        Some(ingress),
    );
    (hub, addr)
}

fn start_inner(
    ha_url: &str,
    ha_token: &str,
    with_ui: bool,
    hub: HubConfig,
    credentials: &str,
    demo: bool,
    ingress: Option<floorlight_app::io_thread::IngressListen>,
) -> TestHub {
    let dir = temp_dir("hub");
    let mut registry = Registry::open(dir.join("hub").join("devices.toml")).unwrap();
    let codes = [Role::Viewer, Role::Controller, Role::Admin].map(|r| registry.issue(r, now_ms()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let house_file = dir.join("home.ron");
    let house_text = if demo {
        floorlight_app::demo::HOUSE_RON
    } else {
        MINIMAL
    };
    std::fs::write(&house_file, house_text).unwrap();
    if !credentials.is_empty() {
        std::fs::write(dir.join("credentials.toml"), credentials).unwrap();
    }
    let (io, local) = spawn(
        &dir,
        &house_file,
        ha_url.to_string(),
        ha_token,
        listener,
        registry,
        with_ui,
        hub,
        demo,
        ingress,
    );
    let fingerprint = HubCert::load_or_create(&dir.join("hub"))
        .unwrap()
        .fingerprint();
    let [viewer, controller, admin] = codes.map(|c| {
        floorlight_testkit::pair(
            &addr,
            &PairRequest {
                fp_proof: Some(plain_proof(&c.code)),
                code: c.code,
                name: "test".into(),
            },
        )
        .expect("pairing")
    });
    TestHub {
        io: Some(io),
        fingerprint,
        ha_url: ha_url.to_string(),
        ha_token: ha_token.into(),
        url: format!("ws://{addr}/ws"),
        addr,
        dir,
        house_file,
        viewer,
        controller,
        admin,
        local,
    }
}

/// The hub's I/O thread on `listener`, with TLS from `dir/hub`.
#[allow(clippy::too_many_arguments)]
fn spawn(
    dir: &std::path::Path,
    house_file: &std::path::Path,
    ha_url: String,
    ha_token: &str,
    listener: TcpListener,
    registry: Registry,
    with_ui: bool,
    hub_config: HubConfig,
    demo: bool,
    ingress: Option<floorlight_app::io_thread::IngressListen>,
) -> (IoThread, Option<ClientEnd>) {
    let wake = IoWake::new();
    let (server, local) = if with_ui {
        let (s, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
        (Some(s), Some(c))
    } else {
        (None, None)
    };
    let house = HouseHost::open(house_file, &dir.join("backups")).unwrap();
    let tls = HubCert::load_or_create(&dir.join("hub")).unwrap();
    let io = IoThread::spawn_with(
        IoConfig {
            ha_url,
            token: Token::new(ha_token),
            ca_file: None,
            refresh: None,
        },
        IoParts {
            local: server,
            hub: Some(HubListen {
                listener,
                registry,
                cli_secret: SECRET.into(),
                tls: Some(tls),
                lock: None,
                ingress,
            }),
            house: Some(house),
            settings: Some(HostFiles {
                hub_toml: dir.join("hub.toml"),
                hub: hub_config,
                credentials: dir.join("credentials.toml"),
            }),
            demo: demo.then(|| floorlight_app::demo::source(now_ms())),
        },
        wake,
    )
    .expect("io thread");
    (io, local)
}

impl TestHub {
    /// Stops the hub (the port closes).
    pub fn stop(&mut self) {
        if let Some(io) = self.io.take() {
            io.shutdown();
        }
    }

    /// Starts the hub again on the same port, with the same devices and certificate.
    pub fn restart(&mut self) {
        self.stop();
        let registry = Registry::open(self.dir.join("hub").join("devices.toml")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let listener = loop {
            match TcpListener::bind(&self.addr) {
                Ok(l) => break l,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("cannot bind {}: {e}", self.addr),
            }
        };
        let (io, _) = spawn(
            &self.dir,
            &self.house_file,
            self.ha_url.clone(),
            &self.ha_token,
            listener,
            registry,
            false,
            HubConfig::default(),
            false,
            None,
        );
        self.io = Some(io);
    }

    /// A client with `token` that has received its first snapshot.
    pub fn client(&self, token: &str) -> MockHubClient {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut c = loop {
            match MockHubClient::connect_hello(&self.url, Some(token)) {
                Ok(c) => break c,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("cannot connect: {e}"),
            }
        };
        c.recv_until(|m| matches!(m, ServerMsg::Snapshot { .. }))
            .expect("snapshot");
        c
    }
}

/// Creates a throw-away CA and a `localhost` server certificate with the `openssl` CLI
/// (valid 30 days; nothing is checked in). Returns (CA PEM path, leaf PEM, leaf key PEM).
pub fn test_pki(dir: &std::path::Path) -> (std::path::PathBuf, Vec<u8>, Vec<u8>) {
    let run = |args: &[&str]| {
        let out = std::process::Command::new("openssl")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("the TLS test needs the `openssl` command");
        assert!(
            out.status.success(),
            "openssl {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let ec = [
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:prime256v1",
        "-nodes",
    ];
    run(&[
        &["req", "-x509"][..],
        &ec,
        &[
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
            "-days",
            "30",
            "-subj",
            "/CN=floorlight test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
        ],
    ]
    .concat());
    std::fs::write(
        dir.join("leaf.ext"),
        "basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1\n",
    )
    .unwrap();
    run(&[
        &["req"][..],
        &ec,
        &[
            "-keyout",
            "leaf.key",
            "-out",
            "leaf.csr",
            "-subj",
            "/CN=localhost",
        ],
    ]
    .concat());
    run(&[
        "x509",
        "-req",
        "-in",
        "leaf.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "leaf.pem",
        "-days",
        "30",
        "-extfile",
        "leaf.ext",
    ]);
    (
        dir.join("ca.pem"),
        std::fs::read(dir.join("leaf.pem")).unwrap(),
        std::fs::read(dir.join("leaf.key")).unwrap(),
    )
}
