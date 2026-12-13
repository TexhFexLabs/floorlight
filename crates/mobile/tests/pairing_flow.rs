//! The iOS app's first run against a real hub on loopback TLS (ADR 0071): a scanned
//! pairing code with the certificate fingerprint pairs after one confirming tap (owner
//! decision E8), the credentials go to the Keychain callback, and the link brings the
//! hub's house and states.

#[path = "../../app/tests/support/mod.rs"]
mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use floorlight_mobile::app::MobileApp;
use floorlight_mobile::config::{Credentials, StartConfig};
use floorlight_mobile::first_run::{Request, Step};
use floorlight_mobile::keys::KeyboardMode;
use floorlight_mobile::platform::{Platform, ScanKind};
use floorlight_protocol::{ClientMsg, Role, ServerMsg};

#[derive(Default)]
struct TestPlatform {
    woken: AtomicBool,
    saved: Mutex<Option<String>>,
}

impl Platform for TestPlatform {
    fn request_redraw(&self) {}
    fn wake(&self) {
        self.woken.store(true, Ordering::SeqCst);
    }
    fn set_keyboard(&self, _: KeyboardMode) {}
    fn save_credentials(&self, json: Option<&str>) {
        if let Ok(mut s) = self.saved.lock() {
            *s = json.map(str::to_owned);
        }
    }
    fn open_url(&self, _: &str) {}
    fn copy_text(&self, _: &str) {}
    fn request_scan(&self, _: ScanKind) {}
}

/// Scans `qr`, waits for the "Pair with <hub>?" confirmation (nothing is paired before
/// it) and taps "Pair".
fn scan_and_confirm(app: &mut MobileApp, p: &TestPlatform, qr: &str) {
    app.scanned(ScanKind::PairingQr, qr.as_bytes());
    assert!(
        run_until(app, p, |a| a
            .first_run()
            .is_some_and(|f| matches!(f.step, Step::ConfirmScan { .. }))),
        "the verified scan asks first"
    );
    assert!(!app.linked() || app.credentials().hub.is_none());
    let pair = app
        .first_run_mut()
        .and_then(|f| f.confirm_scan())
        .expect("Pair sends the pairing");
    app.submit_first_run(pair);
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Wakes the app like Swift's main queue until `done` or 10 s.
fn run_until(
    app: &mut MobileApp,
    p: &TestPlatform,
    mut done: impl FnMut(&MobileApp) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if p.woken.swap(false, Ordering::SeqCst) {
            app.wake();
            app.ui_pass_for_test();
        }
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn a_scanned_code_pairs_and_the_hub_fills_the_app() {
    let hub = support::start_demo(false);
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::IssueCode {
            role: Role::Controller,
        })
        .unwrap();
    let ServerMsg::PairCode {
        code, fingerprint, ..
    } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let fp = fingerprint.expect("the hub sends its fingerprint with the code");
    let dir = std::env::temp_dir().join(format!("fl-mobile-pair-{}", std::process::id()));
    let cfg = StartConfig::parse(&format!(
        r#"{{"data_dir":"{}","device_name":"Test iPhone"}}"#,
        dir.display()
    ))
    .unwrap();
    let platform = Arc::new(TestPlatform::default());
    let mut app = MobileApp::new(&cfg, platform.clone()).unwrap();
    assert!(app.in_first_run());

    scan_and_confirm(
        &mut app,
        &platform,
        &format!("https://{}/pair?code={code}&fp={}", hub.addr, hex(&fp)),
    );
    assert!(
        run_until(&mut app, &platform, MobileApp::linked),
        "paired and linked"
    );
    let saved = platform
        .saved
        .lock()
        .unwrap()
        .clone()
        .expect("credentials saved");
    let stored = serde_json::from_str::<Credentials>(&saved)
        .unwrap()
        .hub
        .unwrap();
    assert_eq!(stored.address, hub.addr);
    assert_eq!(stored.fingerprint, hex(&fp));
    assert!(
        run_until(&mut app, &platform, |a| a.shell().scene.rev > 0
            && a.shell().state.replica.entities().count() > 0),
        "the hub's house and states arrived"
    );

    // the next start uses the stored credentials and skips the first run
    let cfg2 = StartConfig {
        hub: Some(stored),
        ..cfg
    };
    let p2 = Arc::new(TestPlatform::default());
    let mut again = MobileApp::new(&cfg2, p2.clone()).unwrap();
    assert!(again.linked() && !again.in_first_run());
    assert!(run_until(&mut again, &p2, |a| a.shell().scene.rev > 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR 0072: away from home, the first run signs in to Home Assistant; the app reaches the
/// add-on's hub through HA's ingress proxy and keeps only a refresh token.
#[test]
fn a_home_assistant_login_connects_through_ingress() {
    use floorlight_testkit::{MockEntity, MockHa, MockIngress, MockUser, Scenario};
    let mock = MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        users: vec![MockUser {
            username: "felix".into(),
            password: "pw-placeholder".into(),
            mfa_code: Some("246810".into()),
        }],
        ..Scenario::default()
    });
    let (_hub, ingress) = support::start_addon(&mock, &[]);
    mock.enable_ingress(MockIngress {
        slug: "5f3c2b1a_floorlight".into(),
        token: "tok-AbC_1".into(),
        upstream: ingress,
        user_id: "u2".into(),
        user_name: "Felix".into(),
    });
    let dir = std::env::temp_dir().join(format!("fl-mobile-ha-{}", std::process::id()));
    let cfg = StartConfig::parse(&format!(
        r#"{{"data_dir":"{}","device_name":"Test iPhone"}}"#,
        dir.display()
    ))
    .unwrap();
    let platform = Arc::new(TestPlatform::default());
    let mut app = MobileApp::new(&cfg, platform.clone()).unwrap();
    app.first_run_mut().unwrap().open_ha();
    app.submit_first_run(Request::HaLogin {
        url: mock.http_base(),
        user: "felix".into(),
        password: "pw-placeholder".into(),
    });
    assert!(
        run_until(&mut app, &platform, MobileApp::awaiting_ha_code),
        "HA asks for the second factor"
    );
    // a wrong code can be corrected: HA keeps the flow (review phase-13 M1)
    app.submit_first_run(Request::HaMfa {
        code: "000000".into(),
    });
    assert!(
        run_until(&mut app, &platform, |a| ha_error(a).is_some()),
        "the wrong code is reported"
    );
    assert_eq!(
        ha_error(&app).as_deref(),
        Some("ha-login-failed-invalid-code")
    );
    assert!(app.awaiting_ha_code(), "the flow waits for another code");
    app.submit_first_run(Request::HaMfa {
        code: "246810".into(),
    });
    assert!(
        run_until(&mut app, &platform, MobileApp::linked),
        "signed in and linked"
    );
    let saved = platform
        .saved
        .lock()
        .unwrap()
        .clone()
        .expect("credentials saved");
    let creds: Credentials = serde_json::from_str(&saved).unwrap();
    let remote = creds.remote.expect("the HA login is stored");
    assert!(creds.hub.is_none());
    assert!(
        !saved.contains("pw-placeholder"),
        "the password is never stored"
    );
    assert_eq!(remote.device.len(), 32);
    assert_eq!(
        remote.slug.as_deref(),
        Some("5f3c2b1a_floorlight"),
        "the add-on's slug is kept (review phase-13 M10)"
    );
    assert!(
        run_until(&mut app, &platform, |a| a.shell().scene.rev > 0
            && a.shell().state.replica.entities().count() > 0),
        "the hub's house and states arrived through ingress"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first run's Home Assistant form error, if it shows one.
fn ha_error(app: &MobileApp) -> Option<String> {
    match &app.first_run()?.step {
        Step::HaLogin(f) => f.error.clone(),
        _ => None,
    }
}

/// The address form's error, if it shows one.
fn address_error(app: &MobileApp) -> Option<String> {
    match &app.first_run()?.step {
        Step::Address { error, .. } => error.clone(),
        _ => None,
    }
}

fn mock_ha() -> floorlight_testkit::MockHaHandle {
    use floorlight_testkit::{MockEntity, MockHa, MockUser, Scenario};
    MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        users: vec![MockUser {
            username: "felix".into(),
            password: "pw-placeholder".into(),
            mfa_code: None,
        }],
        ..Scenario::default()
    })
}

fn enable_addon(mock: &floorlight_testkit::MockHaHandle) -> support::TestHub {
    let (hub, ingress) = support::start_addon(mock, &[]);
    mock.enable_ingress(floorlight_testkit::MockIngress {
        slug: "5f3c2b1a_floorlight".into(),
        token: "tok-AbC_1".into(),
        upstream: ingress,
        user_id: "u2".into(),
        user_name: "Felix".into(),
    });
    hub
}

/// A fresh code and the hub's fingerprint, as its pairing QR code carries them.
fn pairing_qr(hub: &support::TestHub) -> String {
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::IssueCode {
            role: Role::Controller,
        })
        .unwrap();
    let ServerMsg::PairCode {
        code, fingerprint, ..
    } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    format!(
        "https://{}/pair?code={code}&fp={}",
        hub.addr,
        hex(&fingerprint.unwrap())
    )
}

fn new_app(tag: &str) -> (MobileApp, Arc<TestPlatform>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("fl-mobile-{tag}-{}", std::process::id()));
    let cfg = StartConfig::parse(&format!(
        r#"{{"data_dir":"{}","device_name":"Test iPhone"}}"#,
        dir.display()
    ))
    .unwrap();
    let platform = Arc::new(TestPlatform::default());
    (
        MobileApp::new(&cfg, platform.clone()).unwrap(),
        platform,
        dir,
    )
}

/// Review phase-13 I3: a device the hub revoked forgets its credentials (the Keychain
/// outlives an uninstall), shows the first run with the reason and can pair again.
#[test]
fn a_revoked_device_returns_to_the_first_run_and_pairs_again() {
    let hub = support::start_demo(false);
    let (mut app, platform, dir) = new_app("revoked");
    scan_and_confirm(&mut app, &platform, &pairing_qr(&hub));
    assert!(run_until(&mut app, &platform, |a| a.linked()
        && a.shell().scene.rev > 0));
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::ListDevices).unwrap();
    let ServerMsg::Devices(devices) = admin
        .recv_until(|m| matches!(m, ServerMsg::Devices(_)))
        .unwrap()
    else {
        unreachable!()
    };
    let phone = devices
        .iter()
        .find(|d| &*d.name == "Test iPhone")
        .expect("the phone is paired")
        .id;
    admin.send(&ClientMsg::RevokeDevice { id: phone }).unwrap();
    // the next connect is refused (as after coming back from the background)
    app.set_phase(floorlight_mobile::lifecycle::Phase::Background);
    app.set_phase(floorlight_mobile::lifecycle::Phase::Active);
    assert!(
        run_until(&mut app, &platform, MobileApp::in_first_run),
        "back to the first run"
    );
    assert_eq!(
        address_error(&app).as_deref(),
        Some("ios-setup-lost-access")
    );
    assert_eq!(*app.credentials(), Credentials::default());
    assert_eq!(
        *platform.saved.lock().unwrap(),
        None,
        "the Keychain item is deleted"
    );
    // pairing again reuses the running link
    scan_and_confirm(&mut app, &platform, &pairing_qr(&hub));
    assert!(
        run_until(&mut app, &platform, |a| a.linked()
            && !a.in_first_run()
            && a.credentials().hub.is_some()),
        "paired again"
    );
    assert!(
        run_until(&mut app, &platform, |a| a
            .shell()
            .state
            .replica
            .connection()
            == floorlight_protocol::ConnectionState::Connected),
        "and connected"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review phase-13 I3: a login is stored only once the add-on answers through ingress.
#[test]
fn a_home_assistant_login_without_the_addon_is_not_stored() {
    let mock = mock_ha();
    let (mut app, platform, dir) = new_app("noaddon");
    app.first_run_mut().unwrap().open_ha();
    app.submit_first_run(Request::HaLogin {
        url: mock.http_base(),
        user: "felix".into(),
        password: "pw-placeholder".into(),
    });
    assert!(run_until(&mut app, &platform, |a| ha_error(a).is_some()));
    assert_eq!(ha_error(&app).as_deref(), Some("ios-setup-ha-no-addon"));
    assert!(app.in_first_run() && !app.linked());
    assert_eq!(*platform.saved.lock().unwrap(), None, "nothing stored");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR 0072 / review phase-13 I3: a device paired on the LAN adds the Home Assistant
/// route and keeps both.
#[test]
fn a_device_paired_on_the_lan_adds_home_assistant_access() {
    let hub = support::start_demo(false);
    let mock = mock_ha();
    let _addon = enable_addon(&mock);
    let (mut app, platform, dir) = new_app("addha");
    scan_and_confirm(&mut app, &platform, &pairing_qr(&hub));
    assert!(run_until(&mut app, &platform, MobileApp::linked));
    assert!(app.add_ha_access(), "the form opens over the running link");
    assert!(app.first_run().is_some_and(|f| f.is_adding()));
    app.submit_first_run(Request::HaLogin {
        url: mock.http_base(),
        user: "felix".into(),
        password: "pw-placeholder".into(),
    });
    assert!(
        run_until(&mut app, &platform, |a| !a.in_first_run()),
        "signed in"
    );
    let saved: Credentials =
        serde_json::from_str(&platform.saved.lock().unwrap().clone().unwrap()).unwrap();
    assert!(saved.hub.is_some() && saved.remote.is_some(), "both routes");
    assert!(app.linked());
    // cancelling the form keeps everything
    assert!(app.add_ha_access());
    app.submit_first_run(Request::Close);
    assert!(!app.in_first_run() && app.linked());
    let _ = std::fs::remove_dir_all(&dir);
}
