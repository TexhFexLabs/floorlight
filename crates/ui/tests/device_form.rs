//! The device form with defaults and locks (P10.5.2, design §4.3): a field without an own
//! value follows the default and says so, "Use default" drops an own value, a field an
//! admin locked is read-only on the device, and "Reset to defaults" clears every own value.

mod common;

use common::*;
use floorlight_protocol::{
    ClientMsg, DeviceId, DeviceKey, FieldKey, Profile, ProfileView, Role, ServerMsg,
};
use floorlight_ui::app::page::Page;
use floorlight_ui::app::shell::Shell;
use floorlight_ui::panels::settings::Tab;

const ME: DeviceKey = DeviceKey::Paired(DeviceId(4));

fn layer(pairs: &[(FieldKey, &str)]) -> Profile {
    Profile {
        values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
        ..Profile::default()
    }
}

/// The device form of a session with `role` and this device's `own` layer.
fn open(role: Role, own: Profile) -> (Shell, floorlight_core::ServerEnd, FakeHost) {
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
                own,
                defaults: Profile::default(),
                rev: 2,
                house: "home".into(),
            },
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Device));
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

fn sent_own(server: &floorlight_core::ServerEnd) -> Vec<Profile> {
    drain(server)
        .into_iter()
        .filter_map(|m| match m {
            ClientMsg::SetProfile {
                target: None, own, ..
            } => Some(own),
            _ => None,
        })
        .collect()
}

#[test]
fn inherited_field_says_default() {
    let (mut shell, _s, mut host) = open(Role::Controller, Profile::default());
    let out = pass(&mut shell, &mut host, 100);
    assert!(has(&out, "Default (Automatic)"), "{:?}", texts(&out));
    assert!(!has(&out, "Use default"), "nothing is overridden");
}

#[test]
fn choosing_default_removes_override() {
    let (mut shell, server, mut host) = open(Role::Controller, layer(&[(FieldKey::Osk, "never")]));
    let out = pass(&mut shell, &mut host, 100);
    assert!(!has(&out, "Default (Automatic)"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Use default", 200);
    let out = pass(&mut shell, &mut host, 300);
    assert!(has(&out, "Default (Automatic)"), "{:?}", texts(&out));
    assert!(shell.ui.settings.is_dirty());
    click_label(&mut shell, &mut host, "Save", 400);
    pass(&mut shell, &mut host, 500);
    let sent = sent_own(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].value(FieldKey::Osk, None), None);
}

/// Picking a value on a field that follows the default makes it this device's own value,
/// even when it equals the default.
#[test]
fn picking_a_value_overrides_even_the_default_value() {
    let (mut shell, server, mut host) = open(Role::Controller, Profile::default());
    click_label(&mut shell, &mut host, "Never", 100);
    click_label(&mut shell, &mut host, "Automatic", 200);
    let out = pass(&mut shell, &mut host, 300);
    assert!(!has(&out, "Default (Automatic)"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Save", 400);
    pass(&mut shell, &mut host, 500);
    let sent = sent_own(&server);
    assert_eq!(sent[0].value(FieldKey::Osk, None), Some("auto"), "{sent:?}");
}

#[test]
fn locked_field_is_read_only_for_non_admin() {
    let mut own = layer(&[(FieldKey::Osk, "never")]);
    own.locks.insert(FieldKey::Osk);
    let (mut shell, _s, mut host) = open(Role::Controller, own.clone());
    let out = pass(&mut shell, &mut host, 100);
    assert!(has(&out, "Locked by an admin"), "{:?}", texts(&out));
    assert!(!has(&out, "Use default"), "a locked field keeps its value");
    click_label(&mut shell, &mut host, "Always", 200);
    pass(&mut shell, &mut host, 300);
    assert!(!shell.ui.settings.is_dirty(), "the click changed nothing");
    // an admin may still change it (locks bind the device, not the admin)
    let (mut shell, _s, mut host) = open(Role::Admin, own);
    click_label(&mut shell, &mut host, "Always", 200);
    pass(&mut shell, &mut host, 300);
    assert!(shell.ui.settings.is_dirty());
}

#[test]
fn reset_clears_overrides_after_confirm() {
    let (mut shell, server, mut host) = open(
        Role::Controller,
        layer(&[
            (FieldKey::Osk, "never"),
            (FieldKey::Motion, "reduced"),
            (FieldKey::Name, "Hall"),
        ]),
    );
    click_label(&mut shell, &mut host, "Reset to defaults", 100);
    let out = pass(&mut shell, &mut host, 200);
    assert!(has(&out, "Reset this device?"), "{:?}", texts(&out));
    assert!(sent_own(&server).is_empty(), "nothing before the confirm");
    click_label(&mut shell, &mut host, "Reset", 300);
    pass(&mut shell, &mut host, 400);
    let sent = sent_own(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].value(FieldKey::Osk, None), None);
    assert_eq!(sent[0].value(FieldKey::Motion, None), None);
    assert_eq!(
        sent[0].value(FieldKey::Name, None),
        Some("Hall"),
        "the name is not a default field"
    );
}

/// P10.6.5: the announcement fields are part of the profile, and "Play test" asks the
/// core host for a test announcement on this device's speaker.
#[test]
fn announce_fields_save_and_test_button_sends_test_announce() {
    let (mut shell, server, mut host) = open(Role::Controller, Profile::default());
    let out = pass(&mut shell, &mut host, 60);
    assert!(has(&out, "ANNOUNCEMENTS"), "{:?}", texts(&out));
    assert!(has(&out, "Automatic (room)"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Play test", 100);
    pass(&mut shell, &mut host, 200);
    let msgs = drain(&server);
    assert!(
        msgs.iter().any(|m| matches!(m, ClientMsg::TestAnnounce)),
        "{msgs:?}"
    );
    click_label(&mut shell, &mut host, "Critical only", 300);
    click_label(&mut shell, &mut host, "Save", 400);
    pass(&mut shell, &mut host, 500);
    let sent = sent_own(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].value(FieldKey::AnnounceMin, None), Some("critical"));
}

/// Phase 10 review I1: the hub refuses a viewer's test announcement, so the form does not
/// offer the button; the viewer still picks its speaker and severity.
#[test]
fn viewer_has_no_test_button() {
    let (mut shell, _s, mut host) = open(Role::Viewer, Profile::default());
    let out = pass(&mut shell, &mut host, 60);
    assert!(has(&out, "ANNOUNCEMENTS"), "{:?}", texts(&out));
    assert!(!has(&out, "Play test"), "{:?}", texts(&out));
}

/// Phase 10 review I3 (design §1): the theme picked in the rail is also a row of the device
/// form, with "Default (…)", the default link and a lock like every other field.
#[test]
fn theme_mode_row_saves_to_own_layer() {
    let (mut shell, server, mut host) = open(Role::Controller, Profile::default());
    let out = pass(&mut shell, &mut host, 60);
    assert!(has(&out, "Theme mode"), "{:?}", texts(&out));
    assert!(has(&out, "Dark theme"), "{:?}", texts(&out));
    assert!(has(&out, "Light theme"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Dark", 100);
    click_label(&mut shell, &mut host, "Save", 200);
    pass(&mut shell, &mut host, 300);
    let sent = sent_own(&server);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].value(FieldKey::ThemeMode, None), Some("dark"));
}

/// 1.2.1: "Play test" says how it went, in Home Assistant's words when HA refused it
/// (HA Cloud's "Language de is not supported" used to fail silently).
#[test]
fn test_announcement_shows_home_assistants_answer() {
    let (mut shell, server, mut host) = open(Role::Admin, Profile::default());
    click_label(&mut shell, &mut host, "Play test", 100);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::TestAnnounce)),
        "the test is sent"
    );
    let out = pass(&mut shell, &mut host, 300);
    assert!(
        texts(&out).iter().any(|t| t.starts_with("Sent")),
        "{:?}",
        texts(&out)
    );
    server
        .send(ServerMsg::TestAnnounceResult {
            error: Some("Language de is not supported".into()),
        })
        .unwrap();
    shell.wake(350, &mut host);
    let out = pass(&mut shell, &mut host, 400);
    assert!(
        texts(&out)
            .iter()
            .any(|t| t.contains("Language de is not supported")),
        "{:?}",
        texts(&out)
    );
}
