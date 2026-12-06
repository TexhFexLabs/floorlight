//! The settings window (phase 6 plan, Task 6.1.1).

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, ConnectionState, Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::settings::{ProcessInfo, ProcessRole, SettingsError};
use floorlight_ui::panels::settings::{SettingsAction, Tab};

fn welcome(server: &floorlight_core::ServerEnd, role: Role) {
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
}

fn open_settings(
    size: (u32, u32),
    role: Role,
    lang: &str,
) -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) = shell_with(minimal_house(), size, vec![], lang);
    welcome(&server, role);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let gear = shell
        .ui
        .nav_rect(NavTarget::Settings)
        .expect("settings rail item");
    click(&mut shell, &mut host, gear.center(), 64);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

#[test]
fn viewer_gear_opens_settings() {
    for size in [(800, 480), (1920, 1080)] {
        let (shell, _s, _h) = open_settings(size, Role::Admin, "en");
        assert!(shell.ui.settings.open);
        assert_eq!(shell.ui.page, Page::Settings(Tab::Device));
        assert_eq!(shell.ui.settings.tab, Tab::Device);
        let rail = shell.ui.rail_rect.expect("rail");
        let header = shell.ui.header_rect.expect("header");
        assert!(rail.max.x <= size.0 as f32 && header.max.y <= size.1 as f32);
    }
}

#[test]
fn admin_gets_hub_settings_on_open() {
    let (_shell, server, _h) = open_settings((1920, 1080), Role::Admin, "en");
    let msgs = drain(&server);
    assert!(
        msgs.iter().any(|m| matches!(m, ClientMsg::GetHubSettings)),
        "{msgs:?}"
    );
}

#[test]
fn non_admin_sees_only_this_device() {
    assert_eq!(
        floorlight_ui::panels::settings::SettingsPanel::tabs(false, true, false),
        [Tab::Device]
    );
    assert_eq!(
        floorlight_ui::panels::settings::SettingsPanel::tabs(true, true, false),
        [
            Tab::Device,
            Tab::HomeAssistant,
            Tab::Hub,
            Tab::Devices,
            Tab::Backups,
            Tab::Bundle
        ]
    );
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Viewer, "en");
    assert!(
        !drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::GetHubSettings))
    );
    let out = shell.ui_pass_for_test(200, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "This device"), "{t:?}");
    // Header always shows the "Home Assistant" status chip; no admin settings tabs exist.
    assert_eq!(
        t.iter().filter(|t| t.as_str() == "Home Assistant").count(),
        1,
        "{t:?}"
    );
    assert!(!t.iter().any(|t| t == "Hub" || t == "Backups"), "{t:?}");
}

#[test]
fn client_shows_hub_status_and_version_mismatch() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    host.process = ProcessInfo {
        role: ProcessRole::Client,
        hub: Some("server212:7420".into()),
        ..ProcessInfo::default()
    };
    welcome(&server, Role::Controller);
    server
        .send(ServerMsg::HubLink(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::HubInfo {
            version: "0.9.0".into(),
        })
        .unwrap();
    shell.wake(5, &mut host);
    shell.ui.settings_request = Some(Tab::Device);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(200, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "server212:7420"), "{t:?}");
    assert!(t.iter().any(|t| t == "connected"), "{t:?}");
    assert!(
        t.iter()
            .any(|t| t.contains("0.9.0") && t.contains(env!("CARGO_PKG_VERSION"))),
        "{t:?}"
    );
    // the link drops: shown as not reachable
    server
        .send(ServerMsg::HubLink(ConnectionState::Reconnecting {
            attempt: 1,
            retry_in_ms: 1000,
        }))
        .unwrap();
    shell.wake(300, &mut host);
    let out = shell.ui_pass_for_test(320, &mut host);
    assert!(texts(&out).iter().any(|t| t == "not reachable"));
}

#[test]
fn language_switch_applies_next_frame() {
    let (mut shell, _s, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    let mut s = host.device.clone();
    s.prefs = host.prefs;
    s.language = Some("de".into());
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(s)));
    shell.ui_pass_for_test(200, &mut host);
    assert_eq!(host.stores, 1);
    let out = shell.ui_pass_for_test(216, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "Dieses Gerät"),
        "{:?}",
        texts(&out)
    );
}

#[test]
fn invalid_dim_shows_error_and_does_not_store() {
    let (mut shell, _s, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    let mut s = host.device.clone();
    s.kiosk.dim_s = 60;
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(s)));
    shell.ui_pass_for_test(200, &mut host);
    assert_eq!(host.stores, 0);
    assert_eq!(
        shell.ui.settings.error(),
        Some(SettingsError::DimBeforeHome)
    );
    let out = shell.ui_pass_for_test(216, &mut host);
    assert!(
        texts(&out)
            .iter()
            .any(|t| t.contains("Dimming must come after")),
        "{:?} {:?}",
        texts(&out),
        area_rect(&shell, "settings-window")
    );
}

#[test]
fn theme_import_sends_the_file() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    shell.ui.settings_action = Some(SettingsAction::ImportTheme);
    shell.ui_pass_for_test(200, &mut host);
    assert_eq!(host.picks, [floorlight_ui::app::host::FilePurpose::Theme]);
    host.picked = Some(floorlight_ui::app::host::PickedFile {
        purpose: floorlight_ui::app::host::FilePurpose::Theme,
        name: "ocean.toml".into(),
        bytes: b"name = \"Ocean\"\n".to_vec(),
        too_large: false,
    });
    drain(&server);
    shell.ui_pass_for_test(216, &mut host);
    let msgs = drain(&server);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, ClientMsg::ImportTheme { text, .. } if text.contains("Ocean"))),
        "{msgs:?}"
    );
}

#[test]
fn startup_role_change_offers_restart() {
    let (mut shell, _s, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    host.process.restart_supported = true;
    let mut s = host.device.clone();
    s.startup_role = Some(ProcessRole::HubApp);
    shell.ui.settings_action = Some(SettingsAction::SaveDevice(Box::new(s)));
    shell.ui_pass_for_test(200, &mut host);
    assert!(shell.ui.settings.restart_needed);
}

/// Phase 6 plan, Task 6.1.2: export saves the hub's bytes; import previews, then applies
/// the same bytes.
#[test]
fn bundle_export_and_import_flow() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    drain(&server);
    shell.ui.settings_action = Some(SettingsAction::ExportBundle {
        with_secrets: false,
    });
    shell.ui_pass_for_test(200, &mut host);
    assert!(drain(&server).iter().any(|m| matches!(
        m,
        ClientMsg::ExportBundle {
            with_secrets: false
        }
    )));
    server
        .send(ServerMsg::Bundle {
            name: "x.floorlight".into(),
            bytes: vec![1, 2, 3],
        })
        .unwrap();
    shell.wake(210, &mut host);
    shell.ui_pass_for_test(216, &mut host);
    assert_eq!(
        host.saved_files,
        [("x.floorlight".to_owned(), vec![1, 2, 3])]
    );

    shell.ui.settings_action = Some(SettingsAction::ImportBundle);
    shell.ui_pass_for_test(232, &mut host);
    assert_eq!(host.picks, [floorlight_ui::app::host::FilePurpose::Bundle]);
    host.picked = Some(floorlight_ui::app::host::PickedFile {
        purpose: floorlight_ui::app::host::FilePurpose::Bundle,
        name: "y.floorlight".into(),
        bytes: vec![9, 9],
        too_large: false,
    });
    shell.ui_pass_for_test(248, &mut host);
    let sent = drain(&server);
    assert!(
        sent.iter().any(
            |m| matches!(m, ClientMsg::ImportBundle { apply: false, bytes, .. } if bytes == &[9, 9])
        ),
        "{sent:?}"
    );
    server
        .send(ServerMsg::BundlePreview(floorlight_protocol::BundleDiff {
            houses_new: vec!["home.ron".into()],
            app_version: "1.0.0".into(),
            ..Default::default()
        }))
        .unwrap();
    shell.wake(260, &mut host);
    shell.ui.settings.tab = Tab::Bundle;
    let out = shell.ui_pass_for_test(264, &mut host);
    assert!(
        texts(&out).iter().any(|t| t.contains("home.ron")),
        "{:?}",
        texts(&out)
    );
    shell.ui.settings_action = Some(SettingsAction::ApplyBundle {
        with_secrets: false,
    });
    shell.ui_pass_for_test(280, &mut host);
    let sent = drain(&server);
    assert!(
        sent.iter().any(
            |m| matches!(m, ClientMsg::ImportBundle { apply: true, bytes, .. } if bytes == &[9, 9])
        ),
        "{sent:?}"
    );
}

/// Phase 6 plan, Task 6.1.3: the backups tab lists and restores after a confirmation.
#[test]
fn backups_tab_lists_and_restores() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    drain(&server);
    shell.ui.settings_action = Some(SettingsAction::RefreshBackups);
    shell.ui_pass_for_test(200, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::ListBackups))
    );
    server
        .send(ServerMsg::Backups(vec![floorlight_protocol::BackupEntry {
            name: "home.0001796040000000-000.ron".into(),
            unix_ms: 1_796_040_000_000,
            kind: floorlight_protocol::BackupKind::Rolling,
            bytes: 2048,
        }]))
        .unwrap();
    shell.wake(210, &mut host);
    shell.ui.settings.tab = Tab::Backups;
    let out = shell.ui_pass_for_test(216, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "2026-11-30 12:00 UTC"), "{t:?}");
    assert!(t.iter().any(|t| t == "before a save"), "{t:?}");
    shell.ui.settings_action = Some(SettingsAction::RestoreBackup(
        "home.0001796040000000-000.ron".into(),
    ));
    shell.ui_pass_for_test(232, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::RestoreBackup { name } if name.starts_with("home.")))
    );
}

/// Phase 6 plan, Task 6.2.1: the HA tab walks through password and MFA.
#[test]
fn login_form_walks_through_mfa() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    server
        .send(ServerMsg::HubSettings(floorlight_protocol::HubSettings {
            addon: false,
            tts_engine: None,
            tts_language: None,
            tts_voices: Vec::new(),
            quick: Vec::new(),
            ha_url: Some("ws://ha.local:8123/api/websocket".into()),
            theme: None,
            theme_dark: None,
            theme_light: None,
            port: 7420,
            web: true,
            has_token: false,
            credentials_allowed: true,
            house: None,
            houses: Vec::new(),
            alerts: Default::default(),
        }))
        .unwrap();
    shell.wake(190, &mut host);
    shell.ui.settings.tab = Tab::HomeAssistant;
    let out = shell.ui_pass_for_test(200, &mut host);
    assert!(
        // the section's eyebrow (P8.6.3)
        texts(&out)
            .iter()
            .any(|t| t.eq_ignore_ascii_case("Sign in to Home Assistant")),
        "{:?}",
        texts(&out)
    );
    drain(&server);
    shell.ui.settings_action = Some(SettingsAction::HaLogin {
        url: "ws://ha.local:8123/api/websocket".into(),
        username: "felix".into(),
        password: "pw".into(),
    });
    shell.ui_pass_for_test(216, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::HaLogin { username, .. } if &**username == "felix"))
    );
    server
        .send(ServerMsg::HaLoginState(
            floorlight_protocol::HaLoginState::NeedMfa {
                module: "Authenticator app".into(),
            },
        ))
        .unwrap();
    shell.wake(220, &mut host);
    let out = shell.ui_pass_for_test(232, &mut host);
    assert!(
        texts(&out).iter().any(|t| t.contains("Authenticator app")),
        "{:?}",
        texts(&out)
    );
    shell.ui.settings_action = Some(SettingsAction::HaLoginMfa("123456".into()));
    shell.ui_pass_for_test(248, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::HaLoginMfa { .. }))
    );
    server
        .send(ServerMsg::HaLoginState(
            floorlight_protocol::HaLoginState::Failed {
                code: "invalid-code".into(),
            },
        ))
        .unwrap();
    // HA keeps the flow and asks again (phase 6 review I2)
    server
        .send(ServerMsg::HaLoginState(
            floorlight_protocol::HaLoginState::NeedMfa {
                module: "Authenticator app".into(),
            },
        ))
        .unwrap();
    shell.wake(250, &mut host);
    let out = shell.ui_pass_for_test(264, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "123456"),
        "the code form stays: {:?}",
        texts(&out)
    );
    assert!(
        texts(&out).iter().any(|t| t == "Wrong code."),
        "{:?}",
        texts(&out)
    );
}

/// Phase 6 review I1 and I5: a file over one hub message is refused on the client with a
/// translated message, and the core host's notes are shown in the UI language.
#[test]
fn oversized_bundle_is_refused_and_notes_are_translated() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "de");
    drain(&server);
    shell.ui.settings.tab = Tab::Bundle;
    host.picked = Some(floorlight_ui::app::host::PickedFile {
        purpose: floorlight_ui::app::host::FilePurpose::Bundle,
        name: "big.floorlight".into(),
        bytes: Vec::new(),
        too_large: true,
    });
    let out = shell.ui_pass_for_test(200, &mut host);
    assert!(
        !drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::ImportBundle { .. })),
        "nothing sent"
    );
    let out = if texts(&out).iter().any(|t| t.contains("MiB")) {
        out
    } else {
        shell.ui_pass_for_test(216, &mut host)
    };
    assert!(
        texts(&out).iter().any(|t| t.contains("größer als 15 MiB")),
        "{:?}",
        texts(&out)
    );
    server
        .send(ServerMsg::BundleApplied {
            ok: true,
            notes: vec![
                floorlight_protocol::Notice::new("bundle-note-house").arg("file", "home-2.ron"),
            ],
        })
        .unwrap();
    shell.wake(230, &mut host);
    let out = shell.ui_pass_for_test(232, &mut host);
    assert!(
        texts(&out)
            .iter()
            .any(|t| t == "Haus importiert als home-2.ron."),
        "{:?}",
        texts(&out)
    );
}

/// Phase 6 review I2: the code prompt can be left; the hub hears about it.
#[test]
fn mfa_prompt_can_be_cancelled() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "en");
    drain(&server);
    server
        .send(ServerMsg::HaLoginState(
            floorlight_protocol::HaLoginState::NeedMfa {
                module: "Authenticator app".into(),
            },
        ))
        .unwrap();
    shell.wake(200, &mut host);
    shell.ui.settings_action = Some(SettingsAction::HaLoginCancel);
    shell.ui_pass_for_test(216, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::HaLoginCancel)),
        "cancel sent"
    );
    assert!(shell.state.ha_login().is_none());
}

fn hub_settings_with_houses() -> floorlight_protocol::HubSettings {
    floorlight_protocol::HubSettings {
        addon: false,
        tts_engine: None,
        tts_language: None,
        tts_voices: Vec::new(),
        quick: Vec::new(),
        ha_url: None,
        theme: None,
        theme_dark: None,
        theme_light: None,
        port: 7420,
        web: true,
        has_token: true,
        credentials_allowed: false,
        house: Some("home".into()),
        houses: vec!["flat".into(), "home".into()],
        alerts: Default::default(),
    }
}

/// P7.6.3: the Hub tab shows the active house and switching sends `SelectHouse`; a
/// refusal is shown translated.
#[test]
fn hub_tab_lists_the_houses() {
    let (mut shell, server, mut host) = open_settings((1920, 1080), Role::Admin, "de");
    server
        .send(ServerMsg::HubSettings(hub_settings_with_houses()))
        .unwrap();
    shell.wake(190, &mut host);
    shell.ui.settings.tab = Tab::Hub;
    let out = shell.ui_pass_for_test(200, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "Aktives Haus"), "{t:?}");
    assert!(t.iter().any(|t| t == "home"), "the active house: {t:?}");
    assert!(
        !t.iter().any(|t| t == "flat"),
        "the others only in the open list"
    );
    // open the combo: every house is listed
    let combo = text_pos(&out, "home").expect("the combo");
    click(&mut shell, &mut host, combo, 216);
    let out = shell.ui_pass_for_test(232, &mut host);
    let flat = text_pos(&out, "flat").expect("flat in the list");
    drain(&server);
    click(&mut shell, &mut host, flat, 248);
    shell.ui_pass_for_test(264, &mut host);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::SelectHouse { stem } if &**stem == "flat")),
        "switching sends the request"
    );
    server
        .send(ServerMsg::HouseRefused(
            floorlight_protocol::Notice::new("house-unknown").arg("name", "flat"),
        ))
        .unwrap();
    shell.wake(270, &mut host);
    let out = shell.ui_pass_for_test(280, &mut host);
    assert!(
        texts(&out)
            .iter()
            .any(|t| t.contains("kein Haus") && t.contains("flat")),
        "{:?}",
        texts(&out)
    );
}
