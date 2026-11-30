//! Media players (P4.2.1): tap, controls by supported features, the volume throttle and the
//! overlay card.

use floorlight_core::Replica;
use floorlight_house::{Entity, Object, ObjectKind, OverlayPrefs, OverlayVisibility, from_ron_str};
use floorlight_protocol::{
    AttrValue, Command, EntityRef, EntityState, OptimisticPatch, ServerMsg, SourceId,
};
use floorlight_ui::DeviceRegistry;
use floorlight_ui::devices::media::{MediaControls, media_controls, volume_input};
use floorlight_ui::overlay::*;
use floorlight_ui::panel::PanelMemory;

fn tv() -> EntityRef {
    EntityRef::new(SourceId(0), "media_player.tv")
}

fn st(state: &str, attrs: Vec<(&str, AttrValue)>) -> EntityState {
    let mut attributes: Vec<(Box<str>, AttrValue)> =
        attrs.into_iter().map(|(k, v)| (k.into(), v)).collect();
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    EntityState {
        state: state.into(),
        attributes,
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn replica_with(state: EntityState) -> Replica {
    let mut r = Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: vec![(tv(), state)],
        },
        0,
    );
    r
}

#[test]
fn tap_toggles_play_pause_optimistically() {
    let reg = DeviceRegistry::builtin();
    let s = st("playing", vec![]);
    let kind = reg.resolve(None, "media_player", &s, &ObjectKind::Box);
    assert_eq!(kind.id(), "media");
    let replica = replica_with(s);
    let cmd = kind.on_tap(&replica, &tv()).unwrap();
    let Command::CallService {
        domain,
        service,
        optimistic,
        ..
    } = &cmd;
    assert_eq!(
        (&**domain, &**service),
        ("media_player", "media_play_pause")
    );
    assert_eq!(
        optimistic.as_ref().and_then(|p| p.state.as_deref()),
        Some("paused")
    );
    let paused = replica_with(st("paused", vec![]));
    let Command::CallService { optimistic, .. } = kind.on_tap(&paused, &tv()).unwrap();
    assert_eq!(
        optimistic.and_then(|p: OptimisticPatch| p.state).as_deref(),
        Some("playing")
    );
    // playing glows, idle does not
    assert!(kind.visual(&st("playing", vec![])).emissive[3] > 0.0);
    assert_eq!(kind.visual(&st("idle", vec![])).emissive[3], 0.0);
}

#[test]
fn controls_follow_supported_features() {
    let c = media_controls(&st(
        "playing",
        vec![("supported_features", AttrValue::Num(4.0 + 1.0))],
    ));
    assert_eq!(
        c,
        MediaControls {
            pause: true,
            volume: true,
            ..MediaControls::default()
        }
    );
    let all = media_controls(&st(
        "playing",
        vec![(
            "supported_features",
            AttrValue::Num(f64::from(1 | 4 | 16 | 32 | 2048 | 16384)),
        )],
    ));
    assert!(all.play && all.pause && all.previous && all.next && all.source && all.volume);
    assert_eq!(
        media_controls(&st("idle", vec![])),
        MediaControls::default()
    );
}

#[test]
fn volume_is_rate_limited_and_final_value_sent() {
    let mut mem = PanelMemory::default();
    let mut out = Vec::new();
    for i in 0..30u64 {
        let v = 0.2 + i as f64 * 0.01;
        volume_input(&mut mem, &tv(), v, i * 10, false, &mut out);
    }
    volume_input(&mut mem, &tv(), 0.49, 300, true, &mut out);
    assert!(out.len() <= 4, "{} commands", out.len());
    let Command::CallService { service, data, .. } = out.last().unwrap();
    assert_eq!(&**service, "volume_set");
    assert_eq!(data[0], ("volume_level".into(), AttrValue::Num(0.49)));
}

fn house_with_tv(vis: OverlayVisibility) -> floorlight_house::House {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    h.floors[0].objects.push(Object {
        id: "tv".into(),
        kind: ObjectKind::Box,
        pos: (2.0, 2.0, 0.0),
        yaw: 0.0,
        size: (1.0, 0.1, 0.6),
        entity: Some(Entity("media_player.tv".into())),
        overlay: Some(OverlayPrefs { visibility: vis }),
        fov: None,
        device: None,
        points: vec![],
        remote: None,
        station: None,
        server: None,
        targets: Vec::new(),
    });
    h
}

#[test]
fn card_is_important_while_playing_and_hidden_when_idle_if_when_active() {
    let house = house_with_tv(OverlayVisibility::WhenActive);
    let set = OverlaySet::from_house(&house, &DeviceRegistry::builtin());
    let (_, card) = set
        .iter()
        .find(|(_, w)| w.entities().first() == Some(&tv()))
        .expect("a media card");
    assert_eq!(card.visibility(), OverlayVisibility::WhenActive);
    let playing = replica_with(st("playing", vec![]));
    assert!(card.active(&playing));
    assert_eq!(card.importance(&playing), Importance::Important);
    let paused = replica_with(st("paused", vec![]));
    assert!(card.active(&paused));
    assert_eq!(card.importance(&paused), Importance::Normal);
    let idle = replica_with(st("idle", vec![]));
    assert!(!card.active(&idle));
    // the object's preference sets the visibility
    let always = OverlaySet::from_house(
        &house_with_tv(OverlayVisibility::Always),
        &DeviceRegistry::builtin(),
    );
    assert!(
        always
            .iter()
            .any(|(_, w)| w.entities().first() == Some(&tv())
                && w.visibility() == OverlayVisibility::Always)
    );
}

// --- Sonos groups (P4.2.2)

fn player(id: &str, name: &str, members: &[&str]) -> (EntityRef, EntityState) {
    let mut attrs = vec![("friendly_name", AttrValue::Str(name.into()))];
    if !members.is_empty() || id.contains("sonos") {
        attrs.push((
            "group_members",
            AttrValue::List(
                members
                    .iter()
                    .map(|m| AttrValue::Str((*m).into()))
                    .collect(),
            ),
        ));
    }
    (EntityRef::new(SourceId(0), id), st("playing", attrs))
}

#[test]
fn join_builds_the_service_call() {
    use floorlight_ui::devices::media::join_command;
    let kitchen = EntityRef::new(SourceId(0), "media_player.kitchen");
    let living = EntityRef::new(SourceId(0), "media_player.living");
    let Command::CallService {
        domain,
        service,
        target,
        data,
        optimistic,
    } = join_command(&kitchen, &[living]);
    assert_eq!((&*domain, &*service), ("media_player", "join"));
    assert_eq!(target, kitchen);
    assert_eq!(
        data,
        vec![(
            "group_members".into(),
            AttrValue::List(vec![AttrValue::Str("media_player.living".into())])
        )]
    );
    assert_eq!(optimistic, None, "HA reports the new group on every member");
}

#[test]
fn unjoin_targets_the_member() {
    use floorlight_ui::devices::media::unjoin_command;
    let living = EntityRef::new(SourceId(0), "media_player.living");
    let Command::CallService {
        service,
        target,
        data,
        ..
    } = unjoin_command(&living);
    assert_eq!(&*service, "unjoin");
    assert_eq!(target, living);
    assert!(data.is_empty());
}

#[test]
fn grouped_state_on_every_member() {
    use floorlight_ui::devices::media::{Grouped, grouped};
    let members = [
        "media_player.kitchen",
        "media_player.living",
        "media_player.bath",
    ];
    let mut r = Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: vec![
                player("media_player.kitchen", "Kitchen", &members),
                player("media_player.living", "Living", &members),
                player("media_player.bath", "Bath", &members),
            ],
        },
        0,
    );
    for m in members {
        let id = EntityRef::new(SourceId(0), m);
        assert_eq!(
            grouped(&r, &id),
            Some(Grouped {
                count: 3,
                leader: "Kitchen".into()
            }),
            "{m}"
        );
    }
}

#[test]
fn players_without_group_members_are_not_candidates() {
    use floorlight_ui::devices::media::group_candidates;
    let mut r = Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: vec![
                player("media_player.sonos_a", "A", &[]),
                player("media_player.sonos_b", "B", &[]),
                player("media_player.tv", "TV", &[]),
                (
                    EntityRef::new(SourceId(0), "light.x"),
                    st("on", vec![("group_members", AttrValue::List(vec![]))]),
                ),
            ],
        },
        0,
    );
    let a = EntityRef::new(SourceId(0), "media_player.sonos_a");
    let got: Vec<String> = group_candidates(&r, &a)
        .into_iter()
        .map(|(e, _)| e.id.as_str().to_owned())
        .collect();
    assert_eq!(
        got,
        ["media_player.sonos_b"],
        "not itself, not the TV, not a light"
    );
}

// --- Apple TV remote (P4.2.3)

fn with(entities: &[&str]) -> Replica {
    let mut r = Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: entities
                .iter()
                .map(|e| (EntityRef::new(SourceId(0), e), st("on", vec![])))
                .collect(),
        },
        0,
    );
    r
}

#[test]
fn explicit_remote_wins() {
    use floorlight_ui::devices::media::sibling_remote;
    let r = with(&["media_player.living_tv", "remote.living_tv", "remote.other"]);
    let media = EntityRef::new(SourceId(0), "media_player.living_tv");
    let other = EntityRef::new(SourceId(0), "remote.other");
    assert_eq!(sibling_remote(&r, &media, Some(&other)), Some(other));
    // an explicit one that HA does not know falls back to the sibling
    let gone = EntityRef::new(SourceId(0), "remote.gone");
    assert_eq!(
        sibling_remote(&r, &media, Some(&gone)),
        Some(EntityRef::new(SourceId(0), "remote.living_tv"))
    );
}

#[test]
fn same_object_id_is_found() {
    use floorlight_ui::devices::media::sibling_remote;
    let r = with(&["media_player.living_tv", "remote.living_tv"]);
    let media = EntityRef::new(SourceId(0), "media_player.living_tv");
    assert_eq!(
        sibling_remote(&r, &media, None),
        Some(EntityRef::new(SourceId(0), "remote.living_tv"))
    );
}

#[test]
fn no_remote_no_pad() {
    use floorlight_ui::devices::media::sibling_remote;
    let r = with(&["media_player.kitchen"]);
    let media = EntityRef::new(SourceId(0), "media_player.kitchen");
    assert_eq!(sibling_remote(&r, &media, None), None);
}

#[test]
fn pad_sends_remote_commands() {
    use floorlight_ui::devices::media::{REMOTE_PAD, remote_command};
    let remote = EntityRef::new(SourceId(0), "remote.living_tv");
    assert_eq!(
        REMOTE_PAD,
        [
            "up",
            "down",
            "left",
            "right",
            "select",
            "menu",
            "home",
            "play_pause"
        ]
    );
    for name in REMOTE_PAD {
        let Command::CallService {
            domain,
            service,
            target,
            data,
            optimistic,
        } = remote_command(&remote, name);
        assert_eq!((&*domain, &*service), ("remote", "send_command"));
        assert_eq!(target, remote);
        assert_eq!(data, vec![("command".into(), AttrValue::Str(name.into()))]);
        assert_eq!(optimistic, None);
    }
}

#[test]
fn object_remote_roundtrips_and_binds() {
    use floorlight_house::edit::{EditCommand, EditStack, EntityTarget};
    let mut h = house_with_tv(OverlayVisibility::Always);
    let mut s = EditStack::new(10);
    let floor = h.floors[0].id.clone();
    s.apply(
        &mut h,
        EditCommand::SetEntity {
            floor,
            target: EntityTarget::ObjectRemote("tv".into()),
            entity: Some(Entity("remote.living_tv".into())),
        },
    )
    .unwrap();
    let text = floorlight_house::to_ron_string(&h);
    assert!(
        text.contains(r#"remote: Some(Entity("remote.living_tv"))"#),
        "{text}"
    );
    assert_eq!(from_ron_str(&text).unwrap(), h);
}
