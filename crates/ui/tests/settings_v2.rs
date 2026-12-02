//! The settings page v2 (P8.6.3, design spec §5.4): side navigation, sections, the
//! unsaved-changes bar, the leave prompt, the motion setting and the alert thresholds.

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::shell::Shell;
use floorlight_ui::panels::settings::Tab;

fn open(role: Role) -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    open_with(role, |_| {})
}

fn open_with(
    role: Role,
    prep: impl FnOnce(&mut FakeHost),
) -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    prep(&mut host);
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let gear = shell.ui.nav_rect(NavTarget::Settings).expect("settings");
    click(&mut shell, &mut host, gear.center(), 64);
    settle(&mut shell, &mut host);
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

#[test]
fn dirty_bar_appears_on_change() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    assert!(!has(&pass(&mut shell, &mut host, 100), "Unsaved changes"));
    // markers: All → Important
    click_label(&mut shell, &mut host, "Important", 120);
    let out = pass(&mut shell, &mut host, 300);
    assert!(has(&out, "Unsaved changes"), "{:?}", texts(&out));
}

#[test]
fn discard_restores() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    click_label(&mut shell, &mut host, "Discard", 300);
    let out = pass(&mut shell, &mut host, 500);
    assert!(!has(&out, "Unsaved changes"), "{:?}", texts(&out));
    assert_eq!(host.stores, 0);
}

#[test]
fn save_sends_settings() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    click_label(&mut shell, &mut host, "Save", 300);
    shell.ui_pass_for_test(400, &mut host);
    assert_eq!(host.stores, 1);
    assert_eq!(
        host.prefs.marker_density,
        floorlight_ui::overlay::MarkerDensity::Important
    );
    let out = pass(&mut shell, &mut host, 500);
    assert!(!has(&out, "Unsaved changes"));
}

#[test]
fn leaving_dirty_asks() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    let scene = shell.ui.nav_rect(NavTarget::Scene3d).expect("3D");
    click(&mut shell, &mut host, scene.center(), 300);
    let out = pass(&mut shell, &mut host, 400);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device), "it asks first");
    assert!(has(&out, "Leave without saving?"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Leave", 500);
    shell.ui_pass_for_test(600, &mut host);
    assert_eq!(shell.ui.page, Page::Scene3d);
    assert_eq!(host.stores, 0, "leaving discards");
}

/// Review M2: a link from one settings tab to another (the header's HA chip, a banner)
/// keeps the device form's unsaved edits.
#[test]
fn settings_link_keeps_device_edits() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    shell.ui.page_request = Some(Page::Settings(Tab::HomeAssistant));
    pass(&mut shell, &mut host, 300);
    assert_eq!(shell.ui.page, Page::Settings(Tab::HomeAssistant));
    assert!(shell.ui.settings.is_dirty(), "the edit survives");
    shell.ui.page_request = Some(Page::Settings(Tab::Device));
    pass(&mut shell, &mut host, 400);
    let out = pass(&mut shell, &mut host, 500);
    assert!(has(&out, "Unsaved changes"), "{:?}", texts(&out));
    assert_eq!(host.stores, 0);
}

fn hub_settings() -> floorlight_protocol::HubSettings {
    floorlight_protocol::HubSettings {
        quick: Vec::new(),
        ha_url: None,
        theme: None,
        theme_dark: None,
        theme_light: None,
        port: 7420,
        web: true,
        has_token: true,
        credentials_allowed: true,
        house: None,
        houses: Vec::new(),
        alerts: Default::default(),
        addon: false,
    }
}

/// Review M3: hub-settings edits survive new hub settings and are covered by the leave
/// prompt.
#[test]
fn hub_edits_survive_and_ask_before_leaving() {
    let (mut shell, s, mut host) = open(Role::Admin);
    s.send(ServerMsg::HubSettings(hub_settings())).unwrap();
    shell.wake(90, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Hub));
    pass(&mut shell, &mut host, 100);
    assert!(!shell.ui.settings.is_dirty());
    // theme mode: Auto → Light (a draft edit, nothing sent)
    click_label(&mut shell, &mut host, "Light", 200);
    assert!(
        shell.ui.settings.is_dirty(),
        "a hub edit is an unsaved change"
    );
    // another admin saves: the edit stays
    let mut other = hub_settings();
    other.web = false;
    s.send(ServerMsg::HubSettings(other)).unwrap();
    shell.wake(400, &mut host);
    pass(&mut shell, &mut host, 420);
    assert!(
        shell.ui.settings.is_dirty(),
        "the edit survives the new base"
    );
    // leaving asks
    let scene = shell.ui.nav_rect(NavTarget::Scene3d).expect("3D");
    click(&mut shell, &mut host, scene.center(), 500);
    let out = pass(&mut shell, &mut host, 600);
    assert!(has(&out, "Leave without saving?"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Leave", 700);
    shell.ui_pass_for_test(800, &mut host);
    assert_eq!(shell.ui.page, Page::Scene3d);
    assert!(!shell.ui.settings.is_dirty(), "leaving discards");
}

/// P8.G.3: in the add-on the hub reaches HA through the Supervisor: the page says so and
/// shows no URL, token or sign-in sections (also when opened over Nabu Casa).
#[test]
fn addon_ha_page_shows_the_supervisor_connection() {
    let (mut shell, s, mut host) = open(Role::Admin);
    let mut hs = hub_settings();
    hs.addon = true;
    hs.credentials_allowed = false;
    s.send(ServerMsg::HubSettings(hs)).unwrap();
    shell.wake(90, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::HomeAssistant));
    pass(&mut shell, &mut host, 100);
    let all = texts(&pass(&mut shell, &mut host, 200));
    assert!(
        all.iter().any(|t| t.contains("Home Assistant add-on")),
        "{all:?}"
    );
    // section titles are shown in capitals
    for gone in [
        "SIGN IN TO HOME ASSISTANT",
        "HOME ASSISTANT ACCESS",
        "Access token",
        "Home Assistant URL",
    ] {
        assert!(!all.iter().any(|t| t == gone), "{gone}: {all:?}");
    }
    // outside the add-on the sections stay
    let (mut shell, s, mut host) = open(Role::Admin);
    s.send(ServerMsg::HubSettings(hub_settings())).unwrap();
    shell.wake(90, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::HomeAssistant));
    pass(&mut shell, &mut host, 100);
    let all = texts(&pass(&mut shell, &mut host, 200));
    assert!(
        all.iter().any(|t| t == "SIGN IN TO HOME ASSISTANT"),
        "{all:?}"
    );
    assert!(all.iter().any(|t| t == "Access token"), "{all:?}");
}

/// Every setting the app had before phase 8 is still on the page (plus the new ones).
#[test]
fn every_pre_phase8_setting_present() {
    let (mut shell, _s, mut host) = open_with(Role::Admin, |h| h.process.restart_supported = true);
    let out = pass(&mut shell, &mut host, 100);
    let mut all = texts(&out);
    // the page scrolls: look further down too
    let scroll_at = egui::pos2(900.0, 600.0);
    for i in 0..6 {
        host.events.push(egui::Event::PointerMoved(scroll_at));
        host.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Default::default(),
        });
        all.extend(texts(&pass(&mut shell, &mut host, 200 + i * 40)));
    }
    for want in [
        "Language",
        "Quality",
        "Markers",
        "Room names from",
        "Default view",
        "On-screen keyboard",
        "Motion",
        "Start as",
        "Device name",
        "Back home after",
        "Dim after",
        "Dimmed brightness",
        "Screen off at night",
    ] {
        assert!(all.iter().any(|t| t == want), "{want}: {all:?}");
    }
}

#[test]
fn alert_thresholds_admin_only() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    let mut hs = floorlight_protocol::HubSettings {
        addon: false,
        quick: Vec::new(),
        ha_url: None,
        theme: None,
        theme_dark: None,
        theme_light: None,
        port: 7420,
        web: true,
        has_token: true,
        credentials_allowed: true,
        house: None,
        houses: Vec::new(),
        alerts: Default::default(),
    };
    hs.alerts.open_min = 12;
    _s.send(ServerMsg::HubSettings(hs)).unwrap();
    shell.wake(90, &mut host);
    shell.ui.settings.tab = Tab::Hub;
    shell.ui.page = Page::Settings(Tab::Hub);
    let mut all = texts(&pass(&mut shell, &mut host, 100));
    for i in 0..8 {
        host.events
            .push(egui::Event::PointerMoved(egui::pos2(900.0, 600.0)));
        host.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Default::default(),
        });
        all.extend(texts(&pass(&mut shell, &mut host, 200 + i * 40)));
    }
    assert!(
        all.iter().any(|t| t == "Door or window open after"),
        "{all:?}"
    );
    // a viewer has no hub tab at all
    let (mut shell, _s, mut host) = open(Role::Viewer);
    let all = texts(&pass(&mut shell, &mut host, 100));
    assert!(!all.iter().any(|t| t == "Hub"), "{all:?}");
}

#[test]
fn motion_setting_applies_live() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Expressive", 120);
    click_label(&mut shell, &mut host, "Save", 300);
    shell.ui_pass_for_test(400, &mut host);
    assert_eq!(host.prefs.motion, floorlight_ui::ds::MotionMode::Expressive);
    shell.ui_pass_for_test(420, &mut host);
    assert_eq!(
        floorlight_ui::ds::tokens(shell.egui_ctx()).motion,
        floorlight_ui::ds::MotionMode::Expressive
    );
}
