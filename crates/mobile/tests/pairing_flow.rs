//! The iOS app's first run against a real hub on loopback TLS (ADR 0071): a scanned
//! pairing code with the certificate fingerprint pairs without asking, the credentials go
//! to the Keychain callback, and the link brings the hub's house and states.

#[path = "../../app/tests/support/mod.rs"]
mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use floorlight_mobile::app::MobileApp;
use floorlight_mobile::config::{Credentials, StartConfig};
use floorlight_mobile::first_run::Request;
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

    app.scanned(
        ScanKind::PairingQr,
        format!("https://{}/pair?code={code}&fp={}", hub.addr, hex(&fp)).as_bytes(),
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
    app.submit_first_run(Request::HaLogin {
        url: mock.http_base(),
        user: "felix".into(),
        password: "pw-placeholder".into(),
    });
    assert!(
        run_until(&mut app, &platform, MobileApp::awaiting_ha_code),
        "HA asks for the second factor"
    );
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
    assert!(
        run_until(&mut app, &platform, |a| a.shell().scene.rev > 0
            && a.shell().state.replica.entities().count() > 0),
        "the hub's house and states arrived through ingress"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
