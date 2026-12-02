//! The sans-io session router: role checks, id remapping, broadcast vs. reply, resync.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use floorlight_core::{ClientEnd, Core, HaEvents, SendError, Upstream, Waker, in_proc_pair};
use floorlight_hub::fanout::{
    AdminRequest, Fanout, Lane, Outlet, Routed, SESSION_QUEUE, SessionId,
};
use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, ConnectionState, DeviceId, EntityDiff,
    EntityRef, EntityState, PROTOCOL_VERSION, Role, ServerMsg, SourceId,
};

/// A bounded test outlet the test can read from.
#[derive(Clone)]
struct Queue {
    q: Rc<RefCell<VecDeque<ServerMsg>>>,
    cap: usize,
}

impl Queue {
    fn new(cap: usize) -> Self {
        Self {
            q: Rc::default(),
            cap,
        }
    }

    fn drain(&self) -> Vec<ServerMsg> {
        self.q.borrow_mut().drain(..).collect()
    }
}

impl Outlet for Queue {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError> {
        let mut q = self.q.borrow_mut();
        if q.len() >= self.cap {
            return Err(SendError::Full);
        }
        q.push_back(msg);
        Ok(())
    }
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn add(id: &str, s: &str) -> EntityDiff {
    EntityDiff::Add {
        id: r(id),
        state: EntityState {
            state: s.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        },
    }
}

fn change(id: &str, s: &str) -> ServerMsg {
    ServerMsg::EntityDelta(vec![EntityDiff::Change {
        id: r(id),
        state: Some(s.into()),
        set_attrs: vec![],
        remove_attrs: vec![],
        last_changed: None,
        last_updated: None,
    }])
}

fn connected_core() -> Core {
    let mut core = Core::new();
    let diffs = [add("light.a", "off"), add("light.b", "on")];
    core.on_ha(
        HaEvents {
            diffs: &diffs,
            snapshot_complete: true,
            results: &[],
            state: Some(ConnectionState::Connected),
            events: &[],
            location: None,
        },
        &mut Vec::new(),
    );
    core
}

fn hello() -> ClientMsg {
    ClientMsg::Hello {
        version: PROTOCOL_VERSION,
    }
}

fn toggle(id: u32) -> ClientMsg {
    ClientMsg::Command {
        id: CommandId(id),
        cmd: Command::CallService {
            domain: "light".into(),
            service: "toggle".into(),
            target: r("light.a"),
            data: vec![],
            optimistic: None,
        },
    }
}

/// A greeted remote session; its welcome messages are drained.
fn remote(f: &mut Fanout, core: &mut Core, role: Role, cap: usize) -> (SessionId, Queue) {
    let q = Queue::new(cap);
    let s = f.open(role, Lane::Remote(Box::new(q.clone())));
    assert_eq!(f.on_client(core, s, hello()), None);
    q.drain();
    (s, q)
}

fn upstream_id(u: Option<Routed>) -> CommandId {
    match u {
        Some(Routed::Upstream(Upstream::Command(id, _))) => id,
        other => panic!("expected a command upstream, got {other:?}"),
    }
}

#[test]
fn hello_is_answered_with_welcome_before_snapshot() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    f.set_house(7, "(house)");
    let q = Queue::new(16);
    let s = f.open(Role::Viewer, Lane::Remote(Box::new(q.clone())));
    f.on_client(&mut core, s, hello());
    let got = q.drain();
    assert!(
        matches!(
            &got[..],
            [
                ServerMsg::Hello { error: None, .. },
                ServerMsg::Welcome {
                    role: Role::Viewer,
                    house_rev: 7,
                    device: None,
                },
                ServerMsg::HubInfo { .. },
                ServerMsg::House { rev: 7, .. },
                ServerMsg::ConnectionState(ConnectionState::Connected),
                ServerMsg::Snapshot { entities },
            ] if entities.len() == 2
        ),
        "{got:?}"
    );
}

/// Review focus 2: two clients use the same `CommandId`.
#[test]
fn results_go_to_their_sender() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (a, qa) = remote(&mut f, &mut core, Role::Controller, 16);
    let (b, qb) = remote(&mut f, &mut core, Role::Controller, 16);
    let ga = upstream_id(f.on_client(&mut core, a, toggle(1)));
    let gb = upstream_id(f.on_client(&mut core, b, toggle(1)));
    assert_ne!(ga, gb, "the hub gives each command its own upstream id");
    let err = CommandOutcome::Err {
        code: "home_assistant_error".into(),
        message: "nope".into(),
    };
    let mut msgs = vec![
        ServerMsg::CommandResult {
            id: gb,
            outcome: err.clone(),
        },
        ServerMsg::CommandResult {
            id: ga,
            outcome: CommandOutcome::Ok,
        },
    ];
    f.deliver(&core, &mut msgs);
    assert!(msgs.is_empty());
    assert_eq!(
        qa.drain(),
        [ServerMsg::CommandResult {
            id: CommandId(1),
            outcome: CommandOutcome::Ok
        }]
    );
    assert_eq!(
        qb.drain(),
        [ServerMsg::CommandResult {
            id: CommandId(1),
            outcome: err
        }]
    );
}

#[test]
fn entity_list_requests_are_remapped_too() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (a, qa) = remote(&mut f, &mut core, Role::Admin, 16);
    let (b, qb) = remote(&mut f, &mut core, Role::Admin, 16);
    let Some(Routed::Upstream(Upstream::ListEntities(ra))) =
        f.on_client(&mut core, a, ClientMsg::ListEntities { req: 1 })
    else {
        panic!()
    };
    let Some(Routed::Upstream(Upstream::ListEntities(rb))) =
        f.on_client(&mut core, b, ClientMsg::ListEntities { req: 1 })
    else {
        panic!()
    };
    assert_ne!(ra, rb);
    let mut msgs = Vec::new();
    core.on_entity_list(rb, Ok(vec![]), &mut msgs);
    f.deliver(&core, &mut msgs);
    assert!(qa.drain().is_empty());
    assert!(matches!(
        &qb.drain()[..],
        [ServerMsg::EntityList { req: 1, .. }]
    ));
}

#[test]
fn deltas_reach_every_session() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (_, qa) = remote(&mut f, &mut core, Role::Viewer, 16);
    let (_, qb) = remote(&mut f, &mut core, Role::Controller, 16);
    let mut msgs = vec![change("light.a", "on")];
    f.deliver(&core, &mut msgs);
    assert_eq!(qa.drain(), [change("light.a", "on")]);
    assert_eq!(qb.drain(), [change("light.a", "on")]);
}

#[test]
fn sessions_get_nothing_before_their_hello() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let q = Queue::new(16);
    let s = f.open(Role::Controller, Lane::Remote(Box::new(q.clone())));
    f.deliver(&core, &mut vec![change("light.a", "on")]);
    assert!(q.drain().is_empty());
    assert_eq!(f.on_client(&mut core, s, toggle(1)), None, "no hello yet");
}

#[test]
fn viewer_cannot_command() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (v, q) = remote(&mut f, &mut core, Role::Viewer, 16);
    assert_eq!(f.on_client(&mut core, v, toggle(3)), None);
    let got = q.drain();
    assert!(
        matches!(
            &got[..],
            [ServerMsg::CommandResult {
                id: CommandId(3),
                outcome: CommandOutcome::Err { code, .. }
            }] if &**code == "forbidden"
        ),
        "{got:?}"
    );
}

/// Phase 6 plan, Task 5.F.5: a refused admin-only request is answered, so the client can
/// say why its list stays empty instead of "loading" forever.
#[test]
fn non_admin_list_entities_is_refused() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (v, q) = remote(&mut f, &mut core, Role::Viewer, 16);
    q.drain();
    assert_eq!(
        f.on_client(&mut core, v, ClientMsg::ListEntities { req: 7 }),
        None
    );
    let got = q.drain();
    assert!(
        matches!(&got[..], [ServerMsg::Refused { what }] if &**what == "list-entities"),
        "{got:?}"
    );
}

#[test]
fn controller_cannot_list_entities_or_save() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (c, _q) = remote(&mut f, &mut core, Role::Controller, 16);
    assert_eq!(
        f.on_client(&mut core, c, ClientMsg::ListEntities { req: 1 }),
        None
    );
    assert_eq!(
        f.on_client(
            &mut core,
            c,
            ClientMsg::SaveHouse {
                base_revision: 1,
                doc: "".into()
            }
        ),
        None
    );
}

#[test]
fn local_lane_is_admin() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (server, client): (_, ClientEnd) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 64);
    // whatever is asked for, the in-process UI is the owner's own screen
    let s = f.open(Role::Viewer, Lane::Local(server));
    assert!(f.has_local());
    f.on_client(&mut core, s, hello());
    let got: Vec<ServerMsg> = std::iter::from_fn(|| client.try_recv()).collect();
    assert!(
        got.contains(&ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 0,
            device: None,
        }),
        "{got:?}"
    );
    assert!(matches!(
        f.on_client(&mut core, s, ClientMsg::ListEntities { req: 1 }),
        Some(Routed::Upstream(Upstream::ListEntities(_)))
    ));
    client.send(toggle(9)).unwrap();
    assert_eq!(f.recv_local(), Some((s, toggle(9))));
    assert_eq!(f.recv_local(), None);
    drop(client);
    f.deliver(&core, &mut vec![change("light.a", "on")]);
    assert!(!f.has_local(), "a gone UI closes its session");
}

/// Review focus 4: a stalled client never holds up the others and resyncs later.
#[test]
fn full_queue_resyncs() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (slow, qs) = remote(&mut f, &mut core, Role::Viewer, SESSION_QUEUE);
    let (_, qf) = remote(&mut f, &mut core, Role::Viewer, 1024);
    let mut msgs: Vec<ServerMsg> = (0..300).map(|_| change("light.a", "on")).collect();
    f.deliver(&core, &mut msgs);
    assert!(f.is_desynced(slow));
    assert_eq!(qf.drain().len(), 300, "the fast session got everything");
    assert_eq!(qs.drain().len(), SESSION_QUEUE);
    // drained: the next round resyncs first, and the covered delta is not repeated
    f.resync(&core);
    assert!(!f.is_desynced(slow));
    let got = qs.drain();
    assert!(
        matches!(
            &got[..],
            [
                ServerMsg::ConnectionState(ConnectionState::Connected),
                ServerMsg::Snapshot { entities },
                // current state like the snapshot (P8.5.1)
                ServerMsg::Alerts(alerts),
            ] if entities.len() == 2 && alerts.is_empty()
        ),
        "{got:?}"
    );
    f.deliver(&core, &mut vec![change("light.b", "off")]);
    assert_eq!(qs.drain(), [change("light.b", "off")]);
}

/// Review I5: a session that stalled while another one saved gets the new house after
/// it recovers, not only a snapshot.
#[test]
fn resync_delivers_the_house_saved_meanwhile() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    f.set_house(1, "(one)");
    let (slow, qs) = remote(&mut f, &mut core, Role::Viewer, SESSION_QUEUE);
    let (saver, _qa) = remote(&mut f, &mut core, Role::Admin, 1024);
    let mut msgs: Vec<ServerMsg> = (0..300).map(|_| change("light.a", "on")).collect();
    f.deliver(&core, &mut msgs);
    assert!(f.is_desynced(slow));
    f.house_saved(saver, 2, "(two)", &core);
    qs.drain();
    f.resync(&core);
    let got = qs.drain();
    assert!(
        got.iter()
            .any(|m| matches!(m, ServerMsg::House { rev: 2, doc } if &**doc == "(two)")),
        "{got:?}"
    );
}

#[test]
fn version_mismatch_closes() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let q = Queue::new(16);
    let s = f.open(Role::Admin, Lane::Remote(Box::new(q.clone())));
    assert_eq!(
        // a client from before phase 8 (protocol 1)
        f.on_client(
            &mut core,
            s,
            ClientMsg::Hello {
                version: PROTOCOL_VERSION - 1
            }
        ),
        None
    );
    let got = q.drain();
    assert!(
        matches!(&got[..], [ServerMsg::Hello { error: Some(_), .. }]),
        "{got:?}"
    );
    assert!(!f.is_open(s));
    assert_eq!(f.on_client(&mut core, s, hello()), None);
    assert!(q.drain().is_empty(), "a closed session gets nothing more");
}

#[test]
fn closing_drops_pending_results() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (a, qa) = remote(&mut f, &mut core, Role::Controller, 16);
    let g = upstream_id(f.on_client(&mut core, a, toggle(1)));
    f.close(a);
    assert!(!f.is_open(a));
    f.deliver(
        &core,
        &mut vec![ServerMsg::CommandResult {
            id: g,
            outcome: CommandOutcome::Ok,
        }],
    );
    assert!(qa.drain().is_empty());
}

#[test]
fn device_requests_go_to_the_host_for_admins_only() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (a, _) = remote(&mut f, &mut core, Role::Admin, 16);
    let (c, _) = remote(&mut f, &mut core, Role::Controller, 16);
    assert_eq!(
        f.on_client(&mut core, a, ClientMsg::IssueCode { role: Role::Viewer }),
        Some(Routed::Admin(a, AdminRequest::IssueCode(Role::Viewer)))
    );
    assert_eq!(
        f.on_client(&mut core, a, ClientMsg::RevokeDevice { id: DeviceId(4) }),
        Some(Routed::Admin(a, AdminRequest::RevokeDevice(DeviceId(4))))
    );
    assert_eq!(f.on_client(&mut core, c, ClientMsg::ListDevices), None);
}

#[test]
fn revoking_closes_the_device_sessions() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (a, _) = remote(&mut f, &mut core, Role::Viewer, 16);
    let (b, _) = remote(&mut f, &mut core, Role::Viewer, 16);
    f.bind_device(a, DeviceId(1));
    f.bind_device(b, DeviceId(2));
    f.close_device(DeviceId(1));
    assert!(!f.is_open(a));
    assert!(f.is_open(b));
}

/// P3.1.4: a save goes to the house host; a new revision reaches everyone else.
#[test]
fn house_saves_are_routed_and_broadcast() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    f.set_house(1, "v1");
    let (a, qa) = remote(&mut f, &mut core, Role::Admin, 16);
    let (b, qb) = remote(&mut f, &mut core, Role::Viewer, 16);
    assert_eq!(
        f.on_client(
            &mut core,
            a,
            ClientMsg::SaveHouse {
                base_revision: 1,
                doc: "v2".into()
            }
        ),
        Some(Routed::SaveHouse {
            session: a,
            base: 1,
            doc: "v2".into()
        })
    );
    assert_eq!(
        f.on_client(
            &mut core,
            b,
            ClientMsg::SaveHouse {
                base_revision: 1,
                doc: "x".into()
            }
        ),
        None,
        "viewers cannot save"
    );
    f.house_saved(a, 2, "v2", &core);
    assert!(qa.drain().is_empty(), "the saver already has its document");
    assert_eq!(
        qb.drain(),
        [
            // the viewer's refused save is answered (P5.F.5)
            ServerMsg::Refused {
                what: "save-house".into()
            },
            ServerMsg::HouseRevision { rev: 2 },
            ServerMsg::House {
                rev: 2,
                doc: "v2".into()
            }
        ]
    );
    // any role may ask for the current house
    assert_eq!(f.on_client(&mut core, b, ClientMsg::GetHouse), None);
    assert_eq!(
        qb.drain(),
        [ServerMsg::House {
            rev: 2,
            doc: "v2".into()
        }]
    );
}

/// P4.2.1: every role may ask for artwork; the request goes to the core host with the
/// asking session, never upstream to HA.
#[test]
fn viewer_may_ask_for_artwork() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (v, _q) = remote(&mut f, &mut core, Role::Viewer, 16);
    let got = f.on_client(
        &mut core,
        v,
        ClientMsg::GetArtwork {
            entity: r("media_player.tv"),
        },
    );
    assert_eq!(
        got,
        Some(Routed::Artwork {
            session: v,
            entity: r("media_player.tv"),
        })
    );
}

/// P4.4.2: every role may ask for history; the core host answers the asking session.
#[test]
fn viewer_may_ask_for_history() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (v, _q) = remote(&mut f, &mut core, Role::Viewer, 16);
    let got = f.on_client(
        &mut core,
        v,
        ClientMsg::GetHistory {
            entities: vec![r("sensor.cpu")],
        },
    );
    assert_eq!(
        got,
        Some(Routed::History {
            session: v,
            entities: vec![r("sensor.cpu")],
        })
    );
}

/// P4.4.3: every role receives `Dashboards` after hello and on updates, but only admin
/// may send `SetDashboards`.
#[test]
fn dashboards_reach_every_role_but_only_admin_sets_them() {
    use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
    let mut core = connected_core();
    let mut f = Fanout::new();
    let initial = Dashboards {
        servers: vec![ServerDash {
            id: "zima".into(),
            name: "ZimaBoard".into(),
            tiles: vec![Tile::new(Metric::CpuPercent, vec![r("sensor.cpu")])],
        }],
    };
    f.set_dashboards(initial.clone(), &core);

    let vq = Queue::new(16);
    let v = f.open(Role::Viewer, Lane::Remote(Box::new(vq.clone())));
    assert_eq!(f.on_client(&mut core, v, hello()), None);
    assert!(
        vq.drain()
            .iter()
            .any(|m| m == &ServerMsg::Dashboards(initial.clone())),
        "viewer gets dashboards after hello"
    );

    let updated = Dashboards {
        servers: vec![ServerDash {
            id: "nas".into(),
            name: "NAS".into(),
            tiles: vec![Tile::new(Metric::RamPercent, vec![r("sensor.ram")])],
        }],
    };
    assert_eq!(
        f.on_client(&mut core, v, ClientMsg::SetDashboards(updated.clone())),
        None,
        "viewer cannot set dashboards"
    );

    let (a, aq) = remote(&mut f, &mut core, Role::Admin, 16);
    let _ = aq.drain();
    let got = f.on_client(&mut core, a, ClientMsg::SetDashboards(updated.clone()));
    assert_eq!(
        got,
        Some(Routed::Admin(
            a,
            floorlight_hub::fanout::AdminRequest::SetDashboards(updated.clone())
        ))
    );
    f.set_dashboards(updated.clone(), &core);
    assert!(
        vq.drain()
            .iter()
            .any(|m| m == &ServerMsg::Dashboards(updated.clone()))
    );
    assert!(
        aq.drain()
            .iter()
            .any(|m| m == &ServerMsg::Dashboards(updated.clone()))
    );
}

fn sun(az: f32) -> ServerMsg {
    ServerMsg::Sun(Some(floorlight_protocol::SunState {
        azimuth_deg: az,
        elevation_deg: 30.0,
        day: true,
    }))
}

/// P5.2.1: the sun is broadcast like an HA event.
#[test]
fn sun_is_broadcast_to_every_session() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (_, qa) = remote(&mut f, &mut core, Role::Viewer, 16);
    let (_, qb) = remote(&mut f, &mut core, Role::Admin, 16);
    f.deliver(&core, &mut vec![sun(180.0)]);
    assert_eq!(qa.drain(), [sun(180.0)]);
    assert_eq!(qb.drain(), [sun(180.0)]);
}

/// P5.2.1: a stalled session gets the current sun with its resync.
#[test]
fn resync_sends_the_current_sun() {
    let mut core = connected_core();
    core.on_ha(
        HaEvents {
            diffs: &[],
            snapshot_complete: false,
            results: &[],
            state: None,
            events: &[],
            location: Some(floorlight_core::sun::Location {
                latitude: 52.52,
                longitude: 13.405,
                elevation_m: 34.0,
            }),
        },
        &mut Vec::new(),
    );
    let mut sent = Vec::new();
    core.tick(1_782_036_000_000, &mut sent);
    let mut f = Fanout::new();
    let (slow, qs) = remote(&mut f, &mut core, Role::Viewer, SESSION_QUEUE);
    let mut msgs: Vec<ServerMsg> = (0..300).map(|_| change("light.a", "on")).collect();
    f.deliver(&core, &mut msgs);
    assert!(f.is_desynced(slow));
    qs.drain();
    f.resync(&core);
    let got = qs.drain();
    assert!(
        got.iter().any(|m| matches!(m, ServerMsg::Sun(Some(_)))),
        "{got:?}"
    );
}

fn theme(name: &str) -> floorlight_protocol::theme::ThemeSpec {
    let p = floorlight_protocol::theme::ThemePalette {
        name: name.into(),
        dark: true,
        background: [0.0; 4],
        wall: [0.0; 4],
        floor: [0.0; 4],
        block: [0.0; 4],
        edge: [0.0; 4],
        accent: [0.0; 4],
        text: [0.0; 4],
        panel: [0.0; 4],
        warn: [0.0; 4],
        ..Default::default()
    };
    floorlight_protocol::theme::ThemeSpec {
        mode: floorlight_protocol::theme::ThemeMode::Auto,
        dark: p.clone(),
        light: p,
        available: vec![floorlight_protocol::theme::ThemeEntry {
            name: name.into(),
            dark: true,
        }],
    }
}

/// P5.3.1: the themes follow the house on hello and reach every session on change.
#[test]
fn themes_are_sent_on_hello_and_broadcast() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    f.set_house(1, "(house)");
    f.set_theme(theme("A"), &core);
    let q = Queue::new(16);
    let s = f.open(Role::Viewer, Lane::Remote(Box::new(q.clone())));
    f.on_client(&mut core, s, hello());
    let kinds: Vec<&str> = q
        .drain()
        .iter()
        .map(|m| match m {
            ServerMsg::House { .. } => "house",
            ServerMsg::Theme(_) => "theme",
            ServerMsg::Snapshot { .. } => "snapshot",
            _ => "other",
        })
        .collect();
    let at = |k| kinds.iter().position(|x| *x == k).unwrap();
    assert!(
        at("house") < at("theme") && at("theme") < at("snapshot"),
        "{kinds:?}"
    );
    f.set_theme(theme("B"), &core);
    assert_eq!(q.drain(), [ServerMsg::Theme(Box::new(theme("B")))]);
}

/// Phase 6 plan, Task 6.1.3: a restored house reaches every session, the asking one too.
#[test]
fn house_replaced_reaches_every_session() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (_a, qa) = remote(&mut f, &mut core, Role::Admin, 16);
    let (_b, qb) = remote(&mut f, &mut core, Role::Viewer, 16);
    f.house_replaced(9, "restored", &core);
    for q in [qa, qb] {
        let got = q.drain();
        assert!(
            matches!(
                &got[..],
                [
                    ServerMsg::HouseRevision { rev: 9 },
                    ServerMsg::House { rev: 9, .. }
                ]
            ),
            "{got:?}"
        );
    }
}

/// P8.3.3: `Welcome` carries the paired device's identity so clients can show their name.
#[test]
fn welcome_carries_device() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let q = Queue::new(16);
    let s = f.open(Role::Controller, Lane::Remote(Box::new(q.clone())));
    let dev = floorlight_protocol::DeviceInfo {
        id: floorlight_protocol::DeviceId(7),
        name: "Wanddisplay Flur".into(),
        role: Role::Controller,
        paired_ms: 1_700_000_000_000,
        last_seen_ms: 1_700_000_123_000,
    };
    f.set_device_info(s, dev.clone());
    f.on_client(&mut core, s, hello());
    let mut rep = floorlight_core::Replica::new();
    for m in q.drain() {
        rep.apply(&m, 0);
    }
    assert_eq!(rep.this_device(), Some(&dev));
    assert_eq!(rep.role(), Some(Role::Controller));
}

fn quick(ids: &[&str]) -> Vec<floorlight_protocol::EntityRef> {
    ids.iter()
        .map(|i| floorlight_protocol::EntityRef::new(floorlight_protocol::SourceId(0), i))
        .collect()
}

/// P8.11.2 (ADR 0047): the hub's quick list reaches every role on hello, not only admins.
#[test]
fn quick_list_reaches_viewer_and_controller() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    f.set_house(1, "(house)");
    f.set_quick(quick(&["light.a", "scene.movie"]), &core);
    for role in [Role::Viewer, Role::Controller] {
        let q = Queue::new(16);
        let s = f.open(role, Lane::Remote(Box::new(q.clone())));
        f.on_client(&mut core, s, hello());
        let got = q.drain();
        assert!(
            got.contains(&ServerMsg::QuickList(quick(&["light.a", "scene.movie"]))),
            "{role:?}: {got:?}"
        );
    }
}

/// P8.11.2: a changed list goes out to every greeted session again; an empty one too.
#[test]
fn quick_list_resent_on_change() {
    let mut core = connected_core();
    let mut f = Fanout::new();
    let (_a, qa) = remote(&mut f, &mut core, Role::Admin, 16);
    let (_v, qv) = remote(&mut f, &mut core, Role::Viewer, 16);
    qa.drain();
    qv.drain();
    f.set_quick(quick(&["switch.fan"]), &core);
    for q in [&qa, &qv] {
        assert_eq!(q.drain(), [ServerMsg::QuickList(quick(&["switch.fan"]))]);
    }
    f.set_quick(Vec::new(), &core);
    assert_eq!(qv.drain(), [ServerMsg::QuickList(Vec::new())]);
}
