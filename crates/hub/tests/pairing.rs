//! Pairing codes, device tokens and the device store (P3.1.2, review focus 5). Sans-io.

use floorlight_hub::pairing::{
    CODE_TTL_MS, PAIR_LOCK_MS, PAIR_MAX_FAILS, PairError, Pairing, fp_proof,
};
use floorlight_hub::store::{DeviceStore, StoreError};
use floorlight_protocol::{PairRequest, Role};

const FP: [u8; 32] = [0xab; 32];

fn req(code: &str) -> PairRequest {
    PairRequest {
        code: code.into(),
        name: "Mac".into(),
        fp_proof: Some(fp_proof(code, &FP)),
    }
}

#[test]
fn code_is_six_digits_and_single_use() {
    let mut p = Pairing::new();
    let code = p.issue(Role::Controller, 1_000);
    assert_eq!(code.code.len(), 6);
    assert!(code.code.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(code.expires_ms, 1_000 + CODE_TTL_MS);
    let (token, role) = p.redeem(&req(&code.code), Some(&FP), 2_000).unwrap();
    assert_eq!(role, Role::Controller);
    assert_eq!(token.as_str().len(), 64);
    assert!(token.as_str().bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        p.redeem(&req(&code.code), Some(&FP), 2_001),
        Err(PairError::Wrong),
        "a second pairing with the same code fails"
    );
}

#[test]
fn tokens_and_codes_differ() {
    let mut p = Pairing::new();
    let a = p.issue(Role::Viewer, 0);
    let b = p.issue(Role::Viewer, 0);
    let (ta, _) = p.redeem(&req(&a.code), Some(&FP), 1).unwrap();
    let (tb, _) = p.redeem(&req(&b.code), Some(&FP), 1).unwrap();
    assert_ne!(ta.as_str(), tb.as_str());
}

#[test]
fn expired_code_is_wrong_and_counts() {
    let mut p = Pairing::new();
    let code = p.issue(Role::Admin, 0);
    let late = CODE_TTL_MS + 1;
    for _ in 0..PAIR_MAX_FAILS {
        assert_eq!(
            p.redeem(&req(&code.code), Some(&FP), late),
            Err(PairError::Expired)
        );
    }
    assert_eq!(
        p.redeem(&req(&code.code), Some(&FP), late),
        Err(PairError::Locked {
            until_ms: late + PAIR_LOCK_MS
        })
    );
}

#[test]
fn five_wrong_codes_lock_for_a_minute() {
    let mut p = Pairing::new();
    let code = p.issue(Role::Viewer, 0);
    let wrong = if &*code.code == "000000" {
        "000001"
    } else {
        "000000"
    };
    for _ in 0..PAIR_MAX_FAILS {
        assert_eq!(p.redeem(&req(wrong), Some(&FP), 10), Err(PairError::Wrong));
    }
    assert_eq!(
        p.redeem(&req(&code.code), Some(&FP), 10 + 59_000),
        Err(PairError::Locked {
            until_ms: 10 + PAIR_LOCK_MS
        }),
        "even the right code is refused while locked"
    );
    assert!(p.redeem(&req(&code.code), Some(&FP), 10 + 60_000).is_ok());
}

#[test]
fn malformed_codes_count_as_wrong() {
    let mut p = Pairing::new();
    p.issue(Role::Viewer, 0);
    assert_eq!(p.redeem(&req(""), Some(&FP), 1), Err(PairError::Wrong));
    assert_eq!(
        p.redeem(&req("12345a"), Some(&FP), 1),
        Err(PairError::Wrong)
    );
}

#[test]
fn proof_over_the_seen_fingerprint_is_checked() {
    let mut p = Pairing::new();
    let code = p.issue(Role::Admin, 0);
    let mitm = [0x11; 32];
    let mut r = req(&code.code);
    r.fp_proof = Some(fp_proof(&code.code, &mitm));
    assert_eq!(
        p.redeem(&r, Some(&FP), 1),
        Err(PairError::FingerprintMismatch),
        "the client saw another certificate"
    );
    // the code was not consumed by the refused attempt
    r.fp_proof = Some(fp_proof(&code.code, &FP));
    assert!(p.redeem(&r, Some(&FP), 2).is_ok());
}

/// Review M10: a native request must carry the proof; dropping it (as a man in the
/// middle who forwards the request would) is a mismatch and counts as a failure. Only
/// the browser form (no certificate to see) goes without.
#[test]
fn a_native_request_without_a_proof_is_refused() {
    let mut p = Pairing::new();
    let code = p.issue(Role::Admin, 0);
    let mut r = req(&code.code);
    r.fp_proof = None;
    for t in 1..PAIR_MAX_FAILS {
        assert_eq!(
            p.redeem(&r, Some(&FP), u64::from(t)),
            Err(PairError::FingerprintMismatch)
        );
    }
    // the browser form: no proof expected, and the code still works
    assert!(p.redeem(&r, None, 10).is_ok());
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fl-hub-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn store_keeps_only_hashes() {
    let dir = temp_dir("store");
    let path = dir.join("hub").join("devices.toml");
    let mut p = Pairing::new();
    let code = p.issue(Role::Controller, 0);
    let (token, role) = p.redeem(&req(&code.code), Some(&FP), 1).unwrap();
    let mut store = DeviceStore::load(&path).unwrap();
    assert!(store.is_empty());
    let id = store.add("Kitchen", role, &token, 1_700_000_000_000);
    store.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains(token.as_str()),
        "the token itself is never stored"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let mut again = DeviceStore::load(&path).unwrap();
    assert_eq!(again.check(token.as_str()), Some((id, Role::Controller)));
    assert_eq!(again.check(&"0".repeat(64)), None);
    let list = again.list();
    assert_eq!(list.len(), 1);
    assert_eq!(&*list[0].name, "Kitchen");
    assert!(again.revoke(id));
    assert_eq!(again.check(token.as_str()), None);
    assert!(!again.revoke(id));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review M7: revoking the newest device never hands its id to the next pairing, not
/// even after a restart.
#[test]
fn device_ids_are_never_reused() {
    let dir = temp_dir("ids");
    let path = dir.join("devices.toml");
    let mut p = Pairing::new();
    let mut token = || {
        let code = p.issue(Role::Viewer, 0);
        p.redeem(&req(&code.code), Some(&FP), 1).unwrap().0
    };
    let mut store = DeviceStore::load(&path).unwrap();
    let a = store.add("a", Role::Viewer, &token(), 1);
    let b = store.add("b", Role::Viewer, &token(), 1);
    assert!(store.revoke(b));
    let c = store.add("c", Role::Viewer, &token(), 1);
    assert_ne!(c, b, "the revoked id stays retired");
    assert!(store.contains(a) && store.contains(c) && !store.contains(b));
    assert!(store.revoke(c));
    store.save(&path).unwrap();
    let mut again = DeviceStore::load(&path).unwrap();
    let d = again.add("d", Role::Viewer, &token(), 1);
    assert!(d.0 > c.0, "{d:?} after {c:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review M9: every WebSocket connect and every page load authenticates; the last-seen
/// time reaches the disk at most every 10 minutes per device (SD cards, slow storage).
#[test]
fn last_seen_is_written_at_most_every_ten_minutes() {
    use floorlight_hub::registry::{LAST_SEEN_WRITE_MS, Registry};
    let dir = temp_dir("seen");
    let path = dir.join("devices.toml");
    let mut r = Registry::open(path.clone()).unwrap();
    let code = r.issue(Role::Viewer, 0);
    let res = r.pair(&req(&code.code), Some(&FP), 0).unwrap();
    let on_disk = || {
        let s = DeviceStore::load(&path).unwrap();
        s.list()[0].last_seen_ms
    };
    let t1 = LAST_SEEN_WRITE_MS + 1;
    assert!(r.authenticate(&res.token, t1).is_some());
    assert_eq!(on_disk(), t1, "the first visit after a while is written");
    assert!(r.authenticate(&res.token, t1 + 30_000).is_some());
    assert_eq!(on_disk(), t1, "a visit a moment later is not");
    let list = devices(&mut r);
    assert_eq!(list[0].last_seen_ms, t1 + 30_000, "but it is shown");
    let t2 = t1 + LAST_SEEN_WRITE_MS;
    assert!(r.authenticate(&res.token, t2).is_some());
    assert_eq!(on_disk(), t2);
    let _ = std::fs::remove_dir_all(&dir);
}

fn devices(r: &mut floorlight_hub::registry::Registry) -> Vec<floorlight_protocol::DeviceInfo> {
    match r
        .admin(floorlight_hub::fanout::AdminRequest::ListDevices, 0)
        .0
    {
        floorlight_protocol::ServerMsg::Devices(l) => l,
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn store_refuses_loose_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("loose");
    let path = dir.join("devices.toml");
    std::fs::write(&path, "").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(
        DeviceStore::load(&path),
        Err(StoreError::InsecurePermissions { mode: 0o644, .. })
    ));
    let _ = std::fs::remove_dir_all(&dir);
}
