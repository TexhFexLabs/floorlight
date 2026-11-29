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
