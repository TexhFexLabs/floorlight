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
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(edit)));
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
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(edit)));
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

fn theme_spec(server: &floorlight_core::ServerEnd) {
    use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};
    let pal = |name: &str, dark: bool| {
        ThemePalette {
            name: name.into(),
            dark,
            ..ThemePalette::default()
        }
        .derived()
    };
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
}

/// Opens the rail's theme popover and clicks the theme `name`.
fn pick_theme(shell: &mut floorlight_ui::app::Shell, host: &mut FakeHost, name: &str) {
    use floorlight_ui::app::page::NavTarget;
    let btn = shell
        .ui
        .nav_rect(NavTarget::Theme)
        .expect("theme rail button");
    click(shell, host, btn.center(), 64);
    settle(shell, host);
    let row = shell.ui.theme_popover_rect(name).expect("theme row");
    click(shell, host, row.center(), 96);
    settle(shell, host);
}

/// P10.4.2: any role's pick in the rail popover is this device's theme, saved in its
/// profile at once (no save bar), never in the hub settings.
#[test]
fn viewer_pick_is_saved_for_this_device() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    server
        .send(ServerMsg::Welcome {
            role: Role::Viewer,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    theme_spec(&server);
    profile(&server, Profile::default(), Profile::default(), 3);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    pick_theme(&mut shell, &mut host, "Neon");
    assert_eq!(shell.ui.active_theme_name.as_deref(), Some("Neon"));
    assert!(
        shell.state.take_theme().is_none(),
        "applied once, not again"
    );
    let msgs = drain(&server);
    assert!(
        !msgs
            .iter()
            .any(|m| matches!(m, ClientMsg::SetHubSettings(_))),
        "{msgs:?}"
    );
    let sent = set_profiles(&msgs);
    assert_eq!(sent.len(), 1, "{msgs:?}");
    let (own, base) = &sent[0];
    assert_eq!(*base, 3);
    let get = |k| own.values.get(&k).map(AsRef::as_ref);
    assert_eq!(get(FieldKey::ThemeMode), Some("dark"));
    assert_eq!(get(FieldKey::ThemeDark), Some("Neon"));
    // the hub's answer keeps it
    profile(&server, own.clone(), Profile::default(), 4);
    shell.wake(200, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.active_theme_name.as_deref(), Some("Neon"));
    assert_eq!(host.device.theme.dark.as_deref(), Some("Neon"));
}

/// P10.4.2, review focus 1: an admin-locked theme does not switch from the popover; the
/// popover says why.
#[test]
fn locked_theme_does_not_switch() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server);
    theme_spec(&server);
    let mut own = layer(&[(FieldKey::ThemeDark, "Obsidian")]);
    own.locks.insert(FieldKey::ThemeDark);
    profile(&server, own, Profile::default(), 2);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    pick_theme(&mut shell, &mut host, "Neon");
    assert_eq!(shell.ui.active_theme_name.as_deref(), Some("Obsidian"));
    assert!(set_profiles(&drain(&server)).is_empty());
    let out = shell.ui_pass_for_test(300, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|s| s.contains("locked")), "{t:?}");
}

/// Quality Q-UI-1: an edit saved while the hub was away is merged onto the profile the
/// hub sends at the reconnect, even if an admin changed it meanwhile, and the UI does
/// not fall back to the hub's old values while the hub answers.
#[test]
fn offline_edit_survives_a_newer_hub_profile() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    welcome(&server);
    profile(&server, Profile::default(), Profile::default(), 5);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    server
        .send(ServerMsg::HubLink(ConnectionState::Disconnected))
        .unwrap();
    shell.wake(20, &mut host);
    settle(&mut shell, &mut host);
    let mut edit = host.device.clone();
    edit.language = Some("de".into());
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(edit)));
    settle(&mut shell, &mut host);
    drain(&server);
    // back, and an admin changed this device meanwhile
    server
        .send(ServerMsg::HubLink(ConnectionState::Connected))
        .unwrap();
    welcome(&server);
    profile(
        &server,
        layer(&[(FieldKey::Motion, "reduced")]),
        Profile::default(),
        7,
    );
    shell.wake(60, &mut host);
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1);
    let (own, base) = &sent[0];
    assert_eq!(*base, 7, "based on the profile the hub just sent");
    let get = |k| own.values.get(&k).map(AsRef::as_ref);
    assert_eq!(get(FieldKey::Language), Some("de"));
    assert_eq!(
        get(FieldKey::Motion),
        Some("reduced"),
        "the admin's edit stays"
    );
    assert_eq!(shell.ui.i18n.lang(), "de", "no flash back to the old value");
    assert_eq!(host.device.language.as_deref(), Some("de"));
}

/// Quality Q-UI-2: a theme pick sends only the theme fields; an own value that equals
/// the admin default stays own (it must not follow a later default change).
#[test]
fn theme_pick_keeps_an_own_value_equal_to_the_default() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server);
    theme_spec(&server);
    profile(
        &server,
        layer(&[(FieldKey::Motion, "reduced")]),
        layer(&[(FieldKey::Motion, "reduced")]),
        3,
    );
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    pick_theme(&mut shell, &mut host, "Neon");
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1);
    let own = &sent[0].0;
    let get = |k| own.values.get(&k).map(AsRef::as_ref);
    assert_eq!(get(FieldKey::ThemeDark), Some("Neon"));
    assert_eq!(get(FieldKey::Motion), Some("reduced"));
}

/// Review M1: a second edit before the hub answered the first waits for that answer and
/// goes out on top of it, instead of being refused as a conflict.
#[test]
fn two_quick_edits_both_apply() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server);
    theme_spec(&server);
    profile(&server, Profile::default(), Profile::default(), 3);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    pick_theme(&mut shell, &mut host, "Neon");
    let mut edit = host.device.clone();
    edit.osk = floorlight_ui::app::settings::OskMode::Never;
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(edit)));
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1, "the second edit waits: {sent:?}");
    let (first, base) = sent[0].clone();
    assert_eq!(base, 3);
    // the hub's answer to the first edit
    profile(&server, first, Profile::default(), 4);
    shell.wake(300, &mut host);
    settle(&mut shell, &mut host);
    let sent = set_profiles(&drain(&server));
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (own, base) = &sent[0];
    assert_eq!(*base, 4);
    let get = |k| own.values.get(&k).map(AsRef::as_ref);
    assert_eq!(get(FieldKey::ThemeDark), Some("Neon"));
    assert_eq!(get(FieldKey::Osk), Some("never"));
    assert_eq!(host.device.theme.dark.as_deref(), Some("Neon"));
    assert_eq!(
        host.device.osk,
        floorlight_ui::app::settings::OskMode::Never
    );
}
