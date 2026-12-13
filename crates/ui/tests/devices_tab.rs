//! The Devices tab (P10.5.4, design §4.7): every device with a profile, its state and age,
//! one device's form with a lock per field, and the admin actions. The device side of the
//! actions: a reload asks for the state again, identify shows the name for 5 s.

mod common;

use common::*;
use floorlight_protocol::{
    ClientMsg, DeviceActionKind, DeviceDoKind, DeviceId, DeviceKey, DeviceKind, FieldKey, Profile,
    ProfileEntry, ProfileView, Role, ServerMsg,
};
use floorlight_ui::app::page::Page;
use floorlight_ui::app::shell::Shell;
use floorlight_ui::panels::settings::Tab;

const ME: DeviceKey = DeviceKey::Paired(DeviceId(4));
const TABLET: DeviceKey = DeviceKey::Paired(DeviceId(7));
const OLD: DeviceKey = DeviceKey::Browser([9; 16]);
const DAY_MS: u64 = 86_400_000;
const NOW_MS: u64 = 400 * DAY_MS;

fn entry(key: DeviceKey, name: &str, online: bool, last_seen_ms: u64) -> ProfileEntry {
    ProfileEntry {
        key,
        name: name.into(),
        kind: match key {
            DeviceKey::Browser(_) => DeviceKind::Browser,
            DeviceKey::Local => DeviceKind::HubDisplay,
            DeviceKey::Paired(_) => DeviceKind::App,
        },
        role: Role::Controller,
        online,
        last_seen_ms,
        first_user: None,
    }
}

/// An admin's shell on the Devices tab with three devices: this one, a tablet seen an hour
/// ago and a browser last seen 100 days ago.
fn open() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 4000), vec![], "en");
    host.unix = NOW_MS;
    shell.ui.hub = true;
    for msg in [
        ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 1,
            device: None,
        },
        ServerMsg::Profile {
            key: Some(ME),
            mine: true,
            view: ProfileView {
                house: "home".into(),
                ..ProfileView::default()
            },
        },
        ServerMsg::Profiles(vec![
            entry(ME, "Studio Mac", true, NOW_MS),
            entry(TABLET, "Kitchen tablet", false, NOW_MS - 3_600_000),
            entry(OLD, "Safari iPad", false, NOW_MS - 100 * DAY_MS),
        ]),
    ] {
        server.send(msg).unwrap();
    }
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Devices));
    pass(&mut shell, &mut host, 50);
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

/// Opens the tablet's form: asks the hub for its profile and shows it once it is there.
fn open_tablet(shell: &mut Shell, server: &floorlight_core::ServerEnd, host: &mut FakeHost) {
    drain(server);
    click_label(shell, host, "Kitchen tablet", 100);
    let sent = drain(server);
    assert!(
        sent.contains(&ClientMsg::GetProfile {
            target: Some(TABLET)
        }),
        "{sent:?}"
    );
    server
        .send(ServerMsg::Profile {
            key: Some(TABLET),
            mine: false,
            view: ProfileView {
                own: Profile {
                    values: [(FieldKey::Osk, "never".into())].into(),
                    ..Profile::default()
                },
                rev: 5,
                house: "home".into(),
                ..ProfileView::default()
            },
        })
        .unwrap();
    shell.wake(200, host);
    pass(shell, host, 220);
}

#[test]
fn list_shows_every_device_with_its_state() {
    let (mut shell, server, mut host) = open();
    let sent = drain(&server);
    assert!(sent.contains(&ClientMsg::ListProfiles), "{sent:?}");
    let out = pass(&mut shell, &mut host, 100);
    for name in ["Studio Mac", "Kitchen tablet", "Safari iPad", "Online"] {
        assert!(has(&out, name), "{name}: {:?}", texts(&out));
    }
}

#[test]
fn stale_device_is_greyed_after_90_days() {
    use floorlight_ui::panels::devices::is_stale;
    assert!(!is_stale(
        &entry(TABLET, "t", false, NOW_MS - 89 * DAY_MS),
        NOW_MS
    ));
    assert!(is_stale(
        &entry(OLD, "o", false, NOW_MS - 91 * DAY_MS),
        NOW_MS
    ));
    assert!(
        !is_stale(&entry(OLD, "o", true, NOW_MS - 91 * DAY_MS), NOW_MS),
        "online is never stale"
    );
    let (mut shell, server, mut host) = open();
    let out = pass(&mut shell, &mut host, 100);
    let removes = texts(&out).iter().filter(|t| *t == "Remove").count();
    assert_eq!(removes, 1, "only the stale device: {:?}", texts(&out));
    drain(&server);
    click_label(&mut shell, &mut host, "Remove", 200);
    assert!(drain(&server).is_empty(), "asks first");
    click_label(&mut shell, &mut host, "Really remove", 300);
    let sent = drain(&server);
    assert!(
        sent.contains(&ClientMsg::DeviceAction {
            target: OLD,
            action: DeviceActionKind::Remove
        }),
        "{sent:?}"
    );
}

#[test]
fn lock_toggle_sends_set_locks() {
    let (mut shell, server, mut host) = open();
    open_tablet(&mut shell, &server, &mut host);
    let out = pass(&mut shell, &mut host, 300);
    assert!(has(&out, "Kitchen tablet"), "{:?}", texts(&out));
    assert!(!has(&out, "Device name"), "renamed through the action");
    // the last lock on the form is the kiosk's screensaver orbit (1.3)
    click_label(&mut shell, &mut host, "Lock", 400);
    assert!(shell.ui.settings.is_dirty());
    click_label(&mut shell, &mut host, "Save", 500);
    pass(&mut shell, &mut host, 600);
    let sent = drain(&server);
    let locks = sent.iter().find_map(|m| match m {
        ClientMsg::SetLocks { target, locks } if *target == TABLET => Some(locks.clone()),
        _ => None,
    });
    assert_eq!(locks, Some([FieldKey::KioskOrbit].into()), "{sent:?}");
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, ClientMsg::SetProfile { .. })),
        "no value changed: {sent:?}"
    );
}

#[test]
fn editing_another_device_writes_its_profile() {
    let (mut shell, server, mut host) = open();
    open_tablet(&mut shell, &server, &mut host);
    click_label(&mut shell, &mut host, "Always", 300);
    click_label(&mut shell, &mut host, "Save", 400);
    pass(&mut shell, &mut host, 500);
    let sent = drain(&server);
    let own = sent.iter().find_map(|m| match m {
        ClientMsg::SetProfile {
            target: Some(TABLET),
            own,
            base_rev: 5,
            ..
        } => Some(own.clone()),
        _ => None,
    });
    let own = own.unwrap_or_else(|| panic!("{sent:?}"));
    assert_eq!(own.value(FieldKey::Osk, None), Some("always"));
    assert!(!sent.iter().any(|m| matches!(m, ClientMsg::SetLocks { .. })));
}

#[test]
fn device_actions_go_to_the_hub() {
    let (mut shell, server, mut host) = open();
    open_tablet(&mut shell, &server, &mut host);
    click_label(&mut shell, &mut host, "Identify", 300);
    click_label(&mut shell, &mut host, "Reload", 400);
    let sent = drain(&server);
    for action in [DeviceActionKind::Identify, DeviceActionKind::Reload] {
        assert!(
            sent.contains(&ClientMsg::DeviceAction {
                target: TABLET,
                action: action.clone()
            }),
            "{action:?}: {sent:?}"
        );
    }
}

#[test]
fn identify_shows_overlay_for_5_s() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    host.device.device_name = Some("Hall panel".into());
    let out = pass(&mut shell, &mut host, 900);
    assert!(!has(&out, "This screen is"), "{:?}", texts(&out));
    server
        .send(ServerMsg::DeviceDo(DeviceDoKind::Identify))
        .unwrap();
    shell.wake(1_000, &mut host);
    let out = pass(&mut shell, &mut host, 1_000);
    assert!(has(&out, "This screen is"), "{:?}", texts(&out));
    assert!(has(&out, "Hall panel"), "{:?}", texts(&out));
    let out = pass(&mut shell, &mut host, 5_900);
    assert!(has(&out, "This screen is"), "still there");
    let out = pass(&mut shell, &mut host, 6_100);
    assert!(!has(&out, "This screen is"), "gone after 5 s");
}

#[test]
fn reload_requests_state_again() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    drain(&server);
    server
        .send(ServerMsg::DeviceDo(DeviceDoKind::Reload))
        .unwrap();
    shell.wake(1_000, &mut host);
    pass(&mut shell, &mut host, 1_000);
    let sent = drain(&server);
    assert!(sent.contains(&ClientMsg::GetHouse), "{sent:?}");
    assert!(
        sent.contains(&ClientMsg::GetProfile { target: None }),
        "{sent:?}"
    );
    // a browser reloads the page instead
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    host.page_reloads = Some(0);
    drain(&server);
    server
        .send(ServerMsg::DeviceDo(DeviceDoKind::Reload))
        .unwrap();
    shell.wake(1_000, &mut host);
    pass(&mut shell, &mut host, 1_000);
    assert_eq!(host.page_reloads, Some(1));
    assert!(!drain(&server).contains(&ClientMsg::GetHouse));
}

/// The sidebar badge counts every device with a profile, not only the paired ones.
#[test]
fn devices_badge_counts_every_profile() {
    let (mut shell, _server, mut host) = open();
    let out = pass(&mut shell, &mut host, 100);
    assert!(has(&out, "3"), "{:?}", texts(&out));
}

/// "Add a device" sits above the list: a tile per role with what it may do, and each
/// tile's button issues a code for its role.
#[test]
fn add_a_device_tiles_issue_a_code_per_role() {
    let (mut shell, server, mut host) = open();
    let out = pass(&mut shell, &mut host, 100);
    for s in ["Pair a new device", "Create code"] {
        assert!(has(&out, s), "{s}: {:?}", texts(&out));
    }
    let add = text_pos(&out, "Pair a new device").unwrap();
    let list = text_pos(&out, "Kitchen tablet").unwrap();
    assert!(add.y < list.y, "adding comes before the list");
    drain(&server);
    // text_pos takes the last match: the Admin tile's button
    click_label(&mut shell, &mut host, "Create code", 200);
    let sent = drain(&server);
    assert!(
        sent.contains(&ClientMsg::IssueCode { role: Role::Admin }),
        "{sent:?}"
    );
}

/// The "Lock" toggle in the row of `label` (the first one below the label).
fn lock_of(out: &egui::FullOutput, label: &str) -> egui::Pos2 {
    fn walk(s: &egui::Shape, v: &mut Vec<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == "Lock" => {
                v.push(t.visual_bounding_rect().center());
            }
            egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, v)),
            _ => {}
        }
    }
    let at = text_pos(out, label).unwrap_or_else(|| panic!("{label}: {:?}", texts(out)));
    let mut locks = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut locks);
    }
    locks
        .into_iter()
        .filter(|p| p.y > at.y)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("no lock below {label}"))
}

/// Phase 10 review I3: an admin locks another device's theme in its form.
#[test]
fn admin_locks_another_devices_theme() {
    let (mut shell, server, mut host) = open();
    open_tablet(&mut shell, &server, &mut host);
    let out = pass(&mut shell, &mut host, 300);
    let at = lock_of(&out, "Theme mode");
    click(&mut shell, &mut host, at, 340);
    shell.ui_pass_for_test(380, &mut host);
    click_label(&mut shell, &mut host, "Save", 500);
    pass(&mut shell, &mut host, 600);
    let sent = drain(&server);
    let locks = sent.iter().find_map(|m| match m {
        ClientMsg::SetLocks { target, locks } if *target == TABLET => Some(locks.clone()),
        _ => None,
    });
    let locks = locks.unwrap_or_else(|| panic!("{sent:?}"));
    assert!(locks.contains(&FieldKey::ThemeMode), "{locks:?}");
}

/// Review M6: the hub's own display writes as an admin, so a lock would have no effect
/// there; its form offers none.
#[test]
fn hub_display_form_has_no_locks() {
    let (mut shell, server, mut host) = open();
    server
        .send(ServerMsg::Profiles(vec![
            entry(ME, "Studio Mac", true, NOW_MS),
            entry(DeviceKey::Local, "Hall display", true, NOW_MS),
        ]))
        .unwrap();
    shell.wake(60, &mut host);
    pass(&mut shell, &mut host, 80);
    drain(&server);
    click_label(&mut shell, &mut host, "Hall display", 100);
    server
        .send(ServerMsg::Profile {
            key: Some(DeviceKey::Local),
            mine: false,
            view: ProfileView {
                rev: 2,
                house: "home".into(),
                ..ProfileView::default()
            },
        })
        .unwrap();
    shell.wake(200, &mut host);
    let out = pass(&mut shell, &mut host, 220);
    assert!(
        has(&out, "Theme mode"),
        "the form is shown: {:?}",
        texts(&out)
    );
    assert!(!has(&out, "Lock"), "{:?}", texts(&out));
}
