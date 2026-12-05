//! Device profiles in the session router (phase 10, P10.2.2, ADR 0054/0055): keys, rights,
//! locks, pushes and conflicts.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use floorlight_core::{ClientEnd, Core, SendError, Waker, in_proc_pair};
use floorlight_hub::fanout::{Fanout, Lane, Outlet, Routed, SessionId};
use floorlight_hub::profiles::ProfileStore;
use floorlight_protocol::{
    ClientMsg, DeviceId, DeviceKey, FieldKey, PROTOCOL_VERSION, Profile, ProfileView, Role,
    ServerMsg, Source,
};

#[derive(Clone)]
struct Queue(Rc<RefCell<VecDeque<ServerMsg>>>);

impl Queue {
    fn drain(&self) -> Vec<ServerMsg> {
        self.0.borrow_mut().drain(..).collect()
    }

    /// The profiles in what arrived since the last drain: `(key, mine, view)`.
    fn profiles(&self) -> Vec<(Option<DeviceKey>, bool, ProfileView)> {
        self.drain()
            .into_iter()
            .filter_map(|m| match m {
                ServerMsg::Profile { key, mine, view } => Some((key, mine, view)),
                _ => None,
            })
            .collect()
    }
}

impl Outlet for Queue {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError> {
        self.0.borrow_mut().push_back(msg);
        Ok(())
    }
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn temp_store(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fl-fanprof-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.join("hub").join("device-profiles.toml")
}

fn clock() -> u64 {
    1_700_000_000_000
}

fn fanout(tag: &str) -> Fanout {
    let mut f = Fanout::new();
    f.set_profiles(ProfileStore::open(temp_store(tag)).unwrap(), clock);
    f
}

fn hello() -> ClientMsg {
    ClientMsg::Hello {
        version: PROTOCOL_VERSION,
    }
}

fn open(f: &mut Fanout, role: Role) -> (SessionId, Queue) {
    let q = Queue(Rc::default());
    let s = f.open(role, Lane::Remote(Box::new(q.clone())));
    (s, q)
}

/// A paired remote session after its hello; the greeting is drained.
fn paired(f: &mut Fanout, core: &mut Core, role: Role, id: u32) -> (SessionId, Queue) {
    let (s, q) = open(f, role);
    f.bind_device(s, DeviceId(id));
    f.on_client(core, s, hello());
    q.drain();
    (s, q)
}

/// An HA panel session of `user` after its hello; the greeting is drained.
fn ingress(f: &mut Fanout, core: &mut Core, role: Role, user: &str) -> (SessionId, Queue) {
    let (s, q) = open(f, role);
    f.bind_device(s, DeviceId(u32::MAX));
    f.set_ingress(s, user);
    f.on_client(core, s, hello());
    q.drain();
    (s, q)
}

fn own(pairs: &[(FieldKey, &str)]) -> Profile {
    Profile {
        values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
        ..Profile::default()
    }
}

fn set(target: Option<DeviceKey>, p: Profile, base_rev: u64) -> ClientMsg {
    ClientMsg::SetProfile {
        target,
        house: "home".into(),
        own: p,
        base_rev,
    }
}

#[test]
fn local_session_gets_its_profile_after_welcome() {
    let mut core = Core::new();
    let mut f = fanout("local");
    let (server, client): (_, ClientEnd) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 64);
    let s = f.open(Role::Admin, Lane::Local(server));
    f.on_client(&mut core, s, hello());
    let got: Vec<ServerMsg> = std::iter::from_fn(|| client.try_recv()).collect();
    let welcome = got
        .iter()
        .position(|m| matches!(m, ServerMsg::Welcome { .. }))
        .expect("welcome");
    let profile = got
        .iter()
        .position(|m| {
            matches!(
                m,
                ServerMsg::Profile {
                    key: Some(DeviceKey::Local),
                    mine: true,
                    ..
                }
            )
        })
        .expect("own profile");
    assert!(welcome < profile, "{got:?}");
    assert_eq!(f.device_key(s), Some(DeviceKey::Local));
}

/// Review focus 2: a non-admin cannot write another device, the defaults or locks.
#[test]
fn viewer_cannot_write_other_device() {
    let mut core = Core::new();
    let mut f = fanout("rights");
    let (_, victim) = paired(&mut f, &mut core, Role::Viewer, 2);
    for role in [Role::Viewer, Role::Controller] {
        let (s, q) = paired(&mut f, &mut core, role, 1);
        let other = Some(DeviceKey::Paired(DeviceId(2)));
        for msg in [
            set(other, own(&[(FieldKey::ThemeDark, "Neon")]), 0),
            ClientMsg::SetDefaults(own(&[(FieldKey::ThemeDark, "Neon")])),
            ClientMsg::SetLocks {
                target: DeviceKey::Paired(DeviceId(2)),
                locks: [FieldKey::ThemeDark].into(),
            },
            ClientMsg::GetProfile { target: other },
        ] {
            assert_eq!(f.on_client(&mut core, s, msg), None);
            let got = q.drain();
            assert!(
                matches!(&got[..], [ServerMsg::Refused { .. }]),
                "{role:?}: {got:?}"
            );
        }
        f.close(s);
    }
    assert!(
        victim.profiles().is_empty(),
        "nothing reached the other device"
    );
    let store = f.profiles().unwrap();
    assert!(
        store
            .get(&DeviceKey::Paired(DeviceId(2)))
            .unwrap()
            .own
            .values
            .is_empty()
    );
    assert!(store.defaults().values.is_empty());
}

/// Review focus 1: a locked field cannot be changed from the device, but an admin may.
#[test]
fn locked_field_refused_for_device_but_allowed_for_admin() {
    let mut core = Core::new();
    let mut f = fanout("locks");
    let tablet = DeviceKey::Paired(DeviceId(5));
    let (dev, dq) = paired(&mut f, &mut core, Role::Controller, 5);
    let (adm, aq) = paired(&mut f, &mut core, Role::Admin, 1);
    f.on_client(
        &mut core,
        dev,
        set(None, own(&[(FieldKey::ThemeDark, "Ember")]), 0),
    );
    dq.drain();
    f.on_client(
        &mut core,
        adm,
        ClientMsg::SetLocks {
            target: tablet,
            locks: [FieldKey::ThemeDark].into(),
        },
    );
    let pushed = dq.profiles();
    assert_eq!(pushed.len(), 1);
    assert!(
        pushed[0].2.is_locked(FieldKey::ThemeDark),
        "device sees its lock"
    );
    let admin_got = aq.profiles();
    assert_eq!(admin_got.len(), 1);
    assert_eq!(admin_got[0].0, Some(tablet));
    assert!(!admin_got[0].1, "not the admin's own device");

    // the device tries anyway (a crafted message or the rail popover)
    f.on_client(
        &mut core,
        dev,
        set(None, own(&[(FieldKey::ThemeDark, "Neon")]), 2),
    );
    let got = dq.drain();
    assert!(
        matches!(
            &got[..],
            [ServerMsg::Profile { mine: true, view, .. }, ServerMsg::Refused { .. }]
                if view.get(FieldKey::ThemeDark, None).0 == Some("Ember")
        ),
        "{got:?}"
    );
    // the admin may
    f.on_client(
        &mut core,
        adm,
        set(Some(tablet), own(&[(FieldKey::ThemeDark, "Neon")]), 2),
    );
    let pushed = dq.profiles();
    assert_eq!(pushed[0].2.get(FieldKey::ThemeDark, None).0, Some("Neon"));
}

#[test]
fn write_pushes_to_all_sessions_of_that_key_only() {
    let mut core = Core::new();
    let mut f = fanout("push");
    let (a1, q1) = paired(&mut f, &mut core, Role::Viewer, 7);
    let (_, q2) = paired(&mut f, &mut core, Role::Viewer, 7);
    let (_, other) = paired(&mut f, &mut core, Role::Viewer, 8);
    f.on_client(
        &mut core,
        a1,
        set(None, own(&[(FieldKey::Language, "de")]), 0),
    );
    for q in [&q1, &q2] {
        let got = q.profiles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, Some(DeviceKey::Paired(DeviceId(7))));
        assert_eq!(
            got[0].2.get(FieldKey::Language, None),
            (Some("de"), Source::Own)
        );
        assert_eq!(got[0].2.rev, 1);
    }
    assert!(other.profiles().is_empty());
}

#[test]
fn defaults_push_to_everyone() {
    let mut core = Core::new();
    let mut f = fanout("defaults");
    let (adm, aq) = paired(&mut f, &mut core, Role::Admin, 1);
    let (_, vq) = paired(&mut f, &mut core, Role::Viewer, 2);
    let (_, iq) = ingress(&mut f, &mut core, Role::Controller, "kim");
    let routed = f.on_client(
        &mut core,
        adm,
        ClientMsg::SetDefaults(own(&[
            (FieldKey::ThemeDark, "Neon"),
            (FieldKey::Quality, "ultra"),
        ])),
    );
    let Some(Routed::Defaults(values)) = routed else {
        panic!("the host stores the defaults: {routed:?}");
    };
    assert_eq!(values.len(), 1, "quality is never a default");
    for q in [&aq, &vq, &iq] {
        let got = q.profiles();
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].2.get(FieldKey::ThemeDark, None),
            (Some("Neon"), Source::Default)
        );
    }
}

#[test]
fn stale_write_answers_conflict_and_current_view() {
    let mut core = Core::new();
    let mut f = fanout("conflict");
    let (adm, _) = paired(&mut f, &mut core, Role::Admin, 1);
    let (dev, dq) = paired(&mut f, &mut core, Role::Viewer, 2);
    let key = Some(DeviceKey::Paired(DeviceId(2)));
    f.on_client(
        &mut core,
        adm,
        set(key, own(&[(FieldKey::Motion, "reduced")]), 0),
    );
    dq.drain();
    // an offline edit based on revision 0
    f.on_client(
        &mut core,
        dev,
        set(None, own(&[(FieldKey::Motion, "full")]), 0),
    );
    let got = dq.drain();
    assert!(
        matches!(
            &got[..],
            [ServerMsg::Profile { view, .. }, ServerMsg::ProfileConflict]
                if view.get(FieldKey::Motion, None).0 == Some("reduced") && view.rev == 1
        ),
        "{got:?}"
    );
}

/// Review focus 5: an HA panel browser without storage never creates a device.
#[test]
fn ingress_without_identify_creates_no_device() {
    let mut core = Core::new();
    let mut f = fanout("anon");
    let (adm, _) = paired(&mut f, &mut core, Role::Admin, 1);
    f.on_client(
        &mut core,
        adm,
        ClientMsg::SetDefaults(own(&[(FieldKey::Language, "de")])),
    );
    for _ in 0..3 {
        let (s, q) = open(&mut f, Role::Controller);
        f.bind_device(s, DeviceId(u32::MAX));
        f.set_ingress(s, "kim");
        f.on_client(&mut core, s, hello());
        let got = q.profiles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, None);
        assert!(got[0].1, "it is this session's own (anonymous) profile");
        assert_eq!(got[0].2.get(FieldKey::Language, None).0, Some("de"));
        f.on_client(
            &mut core,
            s,
            set(None, own(&[(FieldKey::Language, "en")]), 0),
        );
        assert!(matches!(&q.drain()[..], [ServerMsg::Refused { .. }]));
        f.close(s);
    }
    let keys: Vec<_> = f.profiles().unwrap().entries().map(|(k, _)| *k).collect();
    assert_eq!(
        keys,
        [DeviceKey::Paired(DeviceId(1))],
        "only the admin's device"
    );
}

#[test]
fn identify_creates_browser_entry_with_first_user() {
    let mut core = Core::new();
    let mut f = fanout("identify");
    let (s, q) = ingress(&mut f, &mut core, Role::Controller, "kim");
    let id = [0x42; 16];
    f.on_client(
        &mut core,
        s,
        ClientMsg::Identify {
            browser: id,
            agent: "Safari iPad".into(),
        },
    );
    let got = q.profiles();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, Some(DeviceKey::Browser(id)));
    assert!(got[0].1);
    let stored = f.profiles().unwrap().get(&DeviceKey::Browser(id)).unwrap();
    assert_eq!(stored.first_user.as_deref(), Some("kim"));
    assert_eq!(stored.agent.as_deref(), Some("Safari iPad"));
    assert_eq!(stored.last_seen_ms, clock());

    // the same browser later, another HA user: same device, first user unchanged
    let (s2, q2) = ingress(&mut f, &mut core, Role::Admin, "alex");
    f.on_client(
        &mut core,
        s2,
        ClientMsg::Identify {
            browser: id,
            agent: "Safari iPad".into(),
        },
    );
    assert_eq!(q2.profiles()[0].0, Some(DeviceKey::Browser(id)));
    let stored = f.profiles().unwrap().get(&DeviceKey::Browser(id)).unwrap();
    assert_eq!(stored.first_user.as_deref(), Some("kim"));

    // a paired client cannot pose as a browser
    let (p, pq) = paired(&mut f, &mut core, Role::Viewer, 3);
    f.on_client(
        &mut core,
        p,
        ClientMsg::Identify {
            browser: [9; 16],
            agent: "x".into(),
        },
    );
    assert!(pq.drain().is_empty());
    assert_eq!(f.device_key(p), Some(DeviceKey::Paired(DeviceId(3))));
}

#[test]
fn without_a_store_profile_requests_are_refused() {
    let mut core = Core::new();
    let mut f = Fanout::new();
    let (s, q) = paired(&mut f, &mut core, Role::Admin, 1);
    f.on_client(&mut core, s, ClientMsg::GetProfile { target: None });
    assert!(matches!(&q.drain()[..], [ServerMsg::Refused { .. }]));
}
