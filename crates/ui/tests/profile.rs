//! Device profiles on the client (phase 10, P10.3.1, ADR 0054): the hub's profile drives
//! this device's settings, a 1.1 device uploads its own once, edits wait while the hub
//! is away, and a lost edit says so.

mod common;

use common::*;
use floorlight_protocol::{
    ClientMsg, ConnectionState, DeviceId, DeviceKey, FieldKey, Profile, ProfileView, Role,
    ServerMsg,
};
use floorlight_ui::panels::settings::SettingsAction;

const ME: DeviceKey = DeviceKey::Paired(DeviceId(4));

fn welcome(server: &floorlight_core::ServerEnd) {
    server
        .send(ServerMsg::Welcome {
            role: Role::Controller,
            house_rev: 1,
            device: None,
        })
        .unwrap();
}

fn layer(pairs: &[(FieldKey, &str)]) -> Profile {
    Profile {
        values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
        ..Profile::default()
    }
}

fn profile(server: &floorlight_core::ServerEnd, own: Profile, defaults: Profile, rev: u64) {
    server
        .send(ServerMsg::Profile {
            key: Some(ME),
            mine: true,
            view: ProfileView {
                own,
                defaults,
                rev,
                house: "home".into(),
            },
        })
        .unwrap();
}

fn set_profiles(msgs: &[ClientMsg]) -> Vec<(Profile, u64)> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::SetProfile {
                target: None,
                own,
                base_rev,
                ..
            } => Some((own.clone(), *base_rev)),
            _ => None,
        })
        .collect()
}

#[test]
fn profile_drives_the_device_settings_and_is_kept_locally() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    welcome(&server);
    profile(
        &server,
        layer(&[(FieldKey::Language, "de")]),
        layer(&[(FieldKey::Motion, "reduced")]),
        3,
    );
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.i18n.lang(), "de");
    assert_eq!(
        host.device.language.as_deref(),
        Some("de"),
        "kept for the next start"
    );
    assert_eq!(host.prefs.motion, floorlight_ui::ds::MotionMode::Reduced);
    assert!(host.device.profile_synced);
    assert!(
        set_profiles(&drain(&server)).is_empty(),
        "a known device uploads nothing"
    );
}

#[test]
fn without_a_hub_the_locally_kept_settings_stay() {
    let (mut shell, _server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    // what the last profile left in the local settings
    host.device.language = Some("de".into());
    host.device.profile_synced = true;
    settle(&mut shell, &mut host);
    assert_eq!(
        shell.ui.i18n.lang(),
        "en",
        "the shell keeps the language it was built with"
    );
    shell.ui.settings_request = Some(floorlight_ui::panels::settings::Tab::Device);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    assert!(!texts(&out).is_empty());
    // without a hub nothing replaces the cached values
    assert_eq!(host.device.language.as_deref(), Some("de"));
    assert_eq!(host.stores, 0);
}

#[test]
fn first_connect_uploads_only_non_default_values_without_theme() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    // a device that ran 1.1: German, a kiosk night, everything else as built in
    host.device.language = Some("de".into());
    host.device.kiosk.night = Some((1320, 360));
    welcome(&server);
    profile(
        &server,
        Profile::default(),
        layer(&[(FieldKey::ThemeDark, "Ember")]),
        0,
    );
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1, "exactly one upload");
    let (own, base) = &sent[0];
    assert_eq!(*base, 0);
    let keys: Vec<FieldKey> = own.values.keys().copied().collect();
    assert_eq!(keys, [FieldKey::Language, FieldKey::KioskNight]);
    assert!(host.device.profile_synced, "never again");

    // the hub answers with the profile that holds them; no second upload
    profile(&server, own.clone(), Profile::default(), 1);
    shell.wake(40, &mut host);
    settle(&mut shell, &mut host);
    assert!(set_profiles(&drain(&server)).is_empty());
    assert_eq!(shell.ui.i18n.lang(), "de");
}

#[test]
fn offline_edit_is_sent_on_reconnect() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    welcome(&server);
    profile(&server, Profile::default(), Profile::default(), 5);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    // the hub goes away
    server
        .send(ServerMsg::HubLink(ConnectionState::Disconnected))
        .unwrap();
    shell.wake(20, &mut host);
    settle(&mut shell, &mut host);
    let mut edit = host.device.clone();
    edit.language = Some("de".into());
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(edit));
    settle(&mut shell, &mut host);
    assert!(
        set_profiles(&drain(&server)).is_empty(),
        "nothing while away"
    );
    assert_eq!(shell.ui.i18n.lang(), "de", "applied at once");
    // back: the edit goes out with the revision it was based on
    server
        .send(ServerMsg::HubLink(ConnectionState::Connected))
        .unwrap();
    welcome(&server);
    profile(&server, Profile::default(), Profile::default(), 5);
    shell.wake(60, &mut host);
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, 5);
    assert_eq!(
        sent[0].0.values.get(&FieldKey::Language).map(AsRef::as_ref),
        Some("de")
    );
}

#[test]
fn online_edit_sends_the_own_layer_and_keeps_unmanaged_fields() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    welcome(&server);
    profile(
        &server,
        layer(&[(FieldKey::ThemeDark, "Neon")]),
        Profile::default(),
        2,
    );
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    let mut edit = host.device.clone();
    edit.osk = floorlight_ui::app::settings::OskMode::Never;
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(edit));
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1);
    let (own, base) = &sent[0];
    assert_eq!(*base, 2);
    assert_eq!(
        own.values.get(&FieldKey::Osk).map(AsRef::as_ref),
        Some("never")
    );
    assert_eq!(
        own.values.get(&FieldKey::ThemeDark).map(AsRef::as_ref),
        Some("Neon"),
        "the theme pick stays"
    );
}

#[test]
fn conflict_shows_banner() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    welcome(&server);
    profile(&server, Profile::default(), Profile::default(), 1);
    server.send(ServerMsg::ProfileConflict).unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(100, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t.contains("changed by an admin")), "{t:?}");
}

/// Themes v3 (P10.4.1): this device's theme from its profile wins over the hub's
/// default; a theme the hub no longer has falls back to the default.
#[test]
fn device_theme_overrides_hub_default() {
    use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    let pal = |name: &str, dark: bool| {
        ThemePalette {
            name: name.into(),
            dark,
            ..ThemePalette::default()
        }
        .derived()
    };
    welcome(&server);
    server
        .send(ServerMsg::Theme(Box::new(ThemeSpec {
            palettes: vec![
                pal("Obsidian", true),
                pal("Papier", false),
                pal("Neon", true),
            ],
            default_mode: ThemeMode::Dark,
            default_dark: "Obsidian".into(),
            default_light: "Papier".into(),
        })))
        .unwrap();
    profile(
        &server,
        layer(&[(FieldKey::ThemeDark, "Neon")]),
        Profile::default(),
        1,
    );
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.active_theme_name.as_deref(), Some("Neon"));
    assert_eq!(
        host.device.theme.dark.as_deref(),
        Some("Neon"),
        "kept for the next start"
    );
    // the theme was removed: the hub's default again
    profile(
        &server,
        layer(&[(FieldKey::ThemeDark, "Removed")]),
        Profile::default(),
        2,
    );
    shell.wake(40, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.active_theme_name.as_deref(), Some("Obsidian"));
}
