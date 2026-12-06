//! 1.2.1: announcements speak a language the TTS engine knows. Home Assistant Cloud lists
//! `de-DE`, not `de`; the hub asks HA for the engines' languages, matches the device's
//! language to them, and tells the device how its test went.

mod support;

use std::time::Duration;

use floorlight_protocol::{ClientMsg, FieldKey, HubSettings, ServerMsg};
use floorlight_testkit::{MockEntity, MockHa, MockHaHandle, MockHubClient, Scenario};
use support::start;

fn mock() -> MockHaHandle {
    MockHa::start(Scenario {
        entities: vec![
            MockEntity::new("light.demo", "off"),
            MockEntity::new("media_player.kitchen", "idle"),
            MockEntity::new("tts.cloud", "unknown"),
        ],
        tts_engines: vec![(
            "tts.cloud".into(),
            vec!["de-AT".into(), "de-DE".into(), "en-US".into()],
        )],
        ..Scenario::default()
    })
}

fn settings_of(c: &mut MockHubClient) -> HubSettings {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HubSettings(_)))
        .unwrap()
    {
        ServerMsg::HubSettings(s) => s,
        _ => unreachable!(),
    }
}

/// Sets this device's speaker and language.
fn set_profile(c: &mut MockHubClient, lang: &str) {
    c.send(&ClientMsg::GetProfile { target: None }).unwrap();
    let ServerMsg::Profile { view, .. } = c
        .recv_until(|m| matches!(m, ServerMsg::Profile { mine: true, .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let mut own = view.own.clone();
    own.values
        .insert(FieldKey::AnnounceSpeaker, "media_player.kitchen".into());
    own.values.insert(FieldKey::Language, lang.into());
    c.send(&ClientMsg::SetProfile {
        target: None,
        house: view.house.clone(),
        own,
        base_rev: view.rev,
    })
    .unwrap();
    c.recv_until(|m| matches!(m, ServerMsg::Profile { mine: true, .. }))
        .unwrap();
}

fn test_result(c: &mut MockHubClient) -> Option<Box<str>> {
    c.send(&ClientMsg::TestAnnounce).unwrap();
    match c
        .recv_until(|m| matches!(m, ServerMsg::TestAnnounceResult { .. }))
        .expect("an answer to the test")
    {
        ServerMsg::TestAnnounceResult { error } => error,
        _ => unreachable!(),
    }
}

fn last_language(mock: &MockHaHandle) -> String {
    let call = mock
        .service_calls()
        .into_iter()
        .rev()
        .find(|c| c.service == "play_media")
        .expect("a play_media call");
    let id = call.data["media_content_id"].as_str().unwrap().to_owned();
    id.split_once("&language=")
        .map_or_else(String::new, |(_, l)| l.to_owned())
}

/// Waits until the hub knows the engines' languages (they arrive after the snapshot).
fn voices(c: &mut MockHubClient) -> HubSettings {
    for _ in 0..50 {
        c.send(&ClientMsg::GetHubSettings).unwrap();
        let s = settings_of(c);
        if !s.tts_voices.is_empty() {
            return s;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the hub never listed the TTS engines");
}

/// A device may play one test per 10 s, so each case uses its own device.
#[test]
fn device_language_is_matched_to_the_engine_and_the_test_reports_back() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    let s = voices(&mut admin);
    assert_eq!(&*s.tts_voices[0].engine, "tts.cloud");
    assert_eq!(s.tts_voices[0].languages.len(), 3);

    // German device, automatic voice: `de-DE`, which HA Cloud plays
    set_profile(&mut admin, "de");
    assert_eq!(test_result(&mut admin), None);
    assert_eq!(last_language(&mock), "de-DE");

    // a voice language set on the hub wins
    let mut s = s;
    s.tts_language = Some("de-AT".into());
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert_eq!(
        settings_of(&mut admin).tts_language.as_deref(),
        Some("de-AT")
    );
    let mut controller = hub.client(&hub.controller.token);
    set_profile(&mut controller, "en");
    assert_eq!(test_result(&mut controller), None);
    assert_eq!(last_language(&mock), "de-AT");
}

#[test]
fn a_language_the_engine_does_not_speak_reports_ha_message() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    let mut s = voices(&mut admin);
    s.tts_language = Some("fr-FR".into());
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    settings_of(&mut admin);
    set_profile(&mut admin, "de");
    let error = test_result(&mut admin).expect("HA refused it");
    assert!(error.contains("Language fr-FR is not supported"), "{error}");
}
