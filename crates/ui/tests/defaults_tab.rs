//! The Defaults tab (P10.5.3, design §4.7): admins set what every device uses unless it
//! chose its own value. It is the device form without the device-only fields (name,
//! quality, the per-house default view, the local start settings), and it writes
//! `SetDefaults`. The theme defaults stay in the Hub tab.

mod common;

use common::*;
use floorlight_protocol::{
    ClientMsg, DeviceId, DeviceKey, FieldKey, Profile, ProfileView, Role, ServerMsg,
};
use floorlight_ui::app::page::Page;
use floorlight_ui::app::shell::Shell;
use floorlight_ui::panels::settings::{SettingsPanel, Tab};

const ME: DeviceKey = DeviceKey::Paired(DeviceId(4));

fn layer(pairs: &[(FieldKey, &str)]) -> Profile {
    Profile {
        values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
        ..Profile::default()
    }
}

/// The Defaults tab of a session with `role` and the admin `defaults`.
fn open(role: Role, defaults: Profile) -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 3400), vec![], "en");
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    server
        .send(ServerMsg::Profile {
            key: Some(ME),
            mine: true,
            view: ProfileView {
                own: layer(&[(FieldKey::Osk, "always")]),
                defaults,
                rev: 2,
                house: "home".into(),
            },
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Defaults));
    pass(&mut shell, &mut host, 50);
    drain(&server);
    (shell, server, host)
}

fn pass(shell: &mut Shell, host: &mut FakeHost, now: u64) -> egui::FullOutput {
    shell.ui_pass_for_test(now, host);
    shell.ui_pass_for_test(now + 16, host)
}

fn click_label(shell: &mut Shell, host: &mut FakeHost, label: &str, now: u64) {
    let out = pass(shell, host, now);
    let at = text_pos(&out, label).unwrap_or_else(|| panic!("{label}: {:?}", texts(&out)));
    click(shell, host, at, now + 40);
    shell.ui_pass_for_test(now + 80, host);
}

fn has(out: &egui::FullOutput, s: &str) -> bool {
    texts(out).iter().any(|t| t == s)
}

fn sent_defaults(server: &floorlight_core::ServerEnd) -> Vec<Profile> {
    drain(server)
        .into_iter()
        .filter_map(|m| match m {
            ClientMsg::SetDefaults(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[test]
fn defaults_tab_is_admin_only() {
    assert!(!SettingsPanel::tabs(false, true, true).contains(&Tab::Defaults));
    assert!(SettingsPanel::tabs(true, true, true).contains(&Tab::Defaults));
    // without device profiles (the browser demo) there are no defaults to edit
    assert!(!SettingsPanel::tabs(true, true, false).contains(&Tab::Defaults));
    // a non-admin asking for the tab gets this device's form
    let (mut shell, _s, mut host) = open(Role::Controller, Profile::default());
    assert_eq!(shell.ui.settings.tab, Tab::Device);
    let out = pass(&mut shell, &mut host, 100);
    assert!(has(&out, "Device name"), "{:?}", texts(&out));
}

#[test]
fn defaults_form_has_no_name_or_quality() {
    let (mut shell, _s, mut host) = open(Role::Admin, Profile::default());
    assert_eq!(shell.ui.settings.tab, Tab::Defaults);
    let out = pass(&mut shell, &mut host, 100);
    assert!(has(&out, "Language"), "{:?}", texts(&out));
    for gone in [
        "Device name",
        "Quality",
        "Default view",
        "Reset to defaults",
    ] {
        assert!(!has(&out, gone), "{gone}: {:?}", texts(&out));
    }
}

/// A field without an admin default shows the built-in value, not this device's own one.
#[test]
fn defaults_form_starts_from_the_admin_defaults() {
    let (mut shell, _s, mut host) = open(Role::Admin, layer(&[(FieldKey::Motion, "reduced")]));
    let out = pass(&mut shell, &mut host, 100);
    // OSK: this device overrides it with "always"; the default is the built-in "Automatic"
    assert!(has(&out, "Default (Automatic)"), "{:?}", texts(&out));
    // Motion has an admin default: "Use built-in" drops it
    assert!(has(&out, "Use default"), "{:?}", texts(&out));
}

#[test]
fn saving_defaults_sends_only_the_changes_on_top_of_the_defaults() {
    let mut defaults = layer(&[
        (FieldKey::Motion, "reduced"),
        (FieldKey::AnnounceMin, "warning"),
    ]);
    defaults.locks.clear();
    let (mut shell, server, mut host) = open(Role::Admin, defaults);
    click_label(&mut shell, &mut host, "Never", 100);
    assert!(shell.ui.settings.is_dirty());
    click_label(&mut shell, &mut host, "Save", 300);
    pass(&mut shell, &mut host, 400);
    let sent = sent_defaults(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let p = &sent[0];
    assert_eq!(p.value(FieldKey::Osk, None), Some("never"));
    assert_eq!(p.value(FieldKey::Motion, None), Some("reduced"), "kept");
    assert_eq!(
        p.value(FieldKey::AnnounceMin, None),
        Some("warning"),
        "a field this form does not show is kept"
    );
    assert_eq!(p.value(FieldKey::Name, None), None);
    assert!(!shell.ui.settings.is_dirty(), "saved");
}

#[test]
fn use_default_on_the_defaults_form_drops_the_admin_default() {
    let (mut shell, server, mut host) = open(Role::Admin, layer(&[(FieldKey::Motion, "reduced")]));
    click_label(&mut shell, &mut host, "Use default", 100);
    click_label(&mut shell, &mut host, "Save", 300);
    pass(&mut shell, &mut host, 400);
    let sent = sent_defaults(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].value(FieldKey::Motion, None), None);
}

/// Leaving the dirty Defaults tab asks first, as every form does (P10.5.1).
#[test]
fn dirty_defaults_tab_counts_as_a_dirty_form() {
    let (mut shell, _s, mut host) = open(Role::Admin, Profile::default());
    click_label(&mut shell, &mut host, "Never", 100);
    assert!(shell.ui.settings.tab_dirty(Tab::Defaults));
    assert_eq!(shell.ui.settings.dirty_tab(), Some(Tab::Defaults));
    shell.ui.settings.discard_tab(Tab::Defaults);
    assert!(!shell.ui.settings.is_dirty());
}

/// Phase 10 review I3: the theme defaults stay in the Hub tab (owner, 2026-12-05), so the
/// Defaults form has no theme rows.
#[test]
fn defaults_form_has_no_theme_rows() {
    let (mut shell, _server, mut host) = open(Role::Admin, Profile::default());
    let out = pass(&mut shell, &mut host, 60);
    assert!(!has(&out, "Theme mode"), "{:?}", texts(&out));
}
