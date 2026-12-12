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
    assert!(has(&out, "Save changes?"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Discard", 500);
    shell.ui_pass_for_test(600, &mut host);
    assert_eq!(shell.ui.page, Page::Scene3d);
    assert_eq!(host.stores, 0, "discarding stores nothing");
}

/// P10.5.1: a link from one settings tab to another (the header's HA chip, a banner)
/// asks too, and Cancel keeps the unsaved edits (review M2).
#[test]
fn settings_link_asks_and_cancel_keeps_device_edits() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    shell.ui.page_request = Some(Page::Settings(Tab::HomeAssistant));
    pass(&mut shell, &mut host, 300);
    // the dialog shows from its second frame (egui sizes an area first)
    let out = pass(&mut shell, &mut host, 340);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device), "it asks first");
    assert!(has(&out, "Save changes?"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Cancel", 400);
    let out = pass(&mut shell, &mut host, 500);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device));
    assert!(shell.ui.settings.is_dirty(), "the edit survives");
    assert!(has(&out, "Unsaved changes"), "{:?}", texts(&out));
    assert_eq!(host.stores, 0);
}

/// P10.5.1: picking another tab in the side navigation with a dirty form asks.
#[test]
fn switching_settings_tab_with_dirty_form_asks() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    click_label(&mut shell, &mut host, "Backups", 300);
    let out = pass(&mut shell, &mut host, 400);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device), "it asks first");
    assert_eq!(shell.ui.settings.tab, Tab::Device);
    assert!(has(&out, "Save changes?"), "{:?}", texts(&out));
    assert!(
        !has(&out, "Unsaved changes"),
        "the bar hides behind the question"
    );
}

#[test]
fn save_in_prompt_saves_then_navigates() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    click_label(&mut shell, &mut host, "Backups", 300);
    click_label(&mut shell, &mut host, "Save", 500);
    pass(&mut shell, &mut host, 600);
    assert_eq!(host.stores, 1);
    assert_eq!(
        host.prefs.marker_density,
        floorlight_ui::overlay::MarkerDensity::Important
    );
    assert_eq!(shell.ui.page, Page::Settings(Tab::Backups));
    assert_eq!(shell.ui.settings.tab, Tab::Backups);
    assert!(!shell.ui.settings.is_dirty());
}

#[test]
fn discard_in_prompt_drops_edits_then_navigates() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    click_label(&mut shell, &mut host, "Backups", 300);
    click_label(&mut shell, &mut host, "Discard", 500);
    pass(&mut shell, &mut host, 600);
    assert_eq!(host.stores, 0);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Backups));
    assert!(!shell.ui.settings.is_dirty());
}

#[test]
fn cancel_stays() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    let scene = shell.ui.nav_rect(NavTarget::Scene3d).expect("3D");
    click(&mut shell, &mut host, scene.center(), 300);
    click_label(&mut shell, &mut host, "Cancel", 500);
    let out = pass(&mut shell, &mut host, 600);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device));
    assert!(!has(&out, "Save changes?"), "{:?}", texts(&out));
    assert!(shell.ui.settings.is_dirty());
    assert_eq!(host.stores, 0);
}

#[test]
fn cmd_s_saves() {
    use floorlight_ui::app::shell::{Key, Modifiers};
    let (mut shell, _s, mut host) = open(Role::Admin);
    click_label(&mut shell, &mut host, "Important", 120);
    shell.set_modifiers(
        Modifiers {
            logo: true,
            ..Default::default()
        },
        &mut host,
    );
    shell.key(Key::Char("s"), false, false, 300, &mut host);
    shell.set_modifiers(Modifiers::default(), &mut host);
    pass(&mut shell, &mut host, 400);
    assert_eq!(host.stores, 1);
    assert!(!shell.ui.settings.is_dirty());
}

/// P10.5.1: closing the window with a dirty form asks first; Discard then quits.
#[test]
fn closing_the_window_with_dirty_form_asks() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    assert!(shell.close_requested(), "a clean form closes at once");
    click_label(&mut shell, &mut host, "Important", 120);
    assert!(!shell.close_requested(), "a dirty form asks first");
    let out = pass(&mut shell, &mut host, 300);
    assert!(has(&out, "Save changes?"), "{:?}", texts(&out));
    assert!(!shell.take_quit());
    click_label(&mut shell, &mut host, "Discard", 400);
    pass(&mut shell, &mut host, 500);
    assert!(shell.take_quit(), "Discard quits");
    assert_eq!(host.stores, 0);
}

/// P10.5.1: the host learns about unsaved edits (the web client's `beforeunload`).
#[test]
fn host_is_told_about_unsaved_changes() {
    let (mut shell, _s, mut host) = open(Role::Admin);
    assert!(!host.unsaved);
    click_label(&mut shell, &mut host, "Important", 120);
    pass(&mut shell, &mut host, 300);
    assert!(host.unsaved);
    click_label(&mut shell, &mut host, "Discard", 400);
    pass(&mut shell, &mut host, 500);
    assert!(!host.unsaved);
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
        tts_engine: None,
        tts_language: None,
        tts_voices: Vec::new(),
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
    assert!(has(&out, "Save changes?"), "{:?}", texts(&out));
    click_label(&mut shell, &mut host, "Discard", 700);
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
        "Sign in to Home Assistant",
        "Home Assistant access",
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
        all.iter().any(|t| t == "Sign in to Home Assistant"),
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

/// P10.5.1: the hub tab has no inline save button any more; an edit shows the floating
/// bar, and its Save sends the hub settings.
#[test]
fn hub_tab_shows_floating_bar_when_dirty() {
    let (mut shell, s, mut host) = open(Role::Admin);
    s.send(ServerMsg::HubSettings(hub_settings())).unwrap();
    shell.wake(90, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Hub));
    let out = pass(&mut shell, &mut host, 100);
    assert!(!has(&out, "Unsaved changes"), "{:?}", texts(&out));
    assert!(
        !has(&out, "Save"),
        "no inline save button: {:?}",
        texts(&out)
    );
    click_label(&mut shell, &mut host, "Light", 200);
    let out = pass(&mut shell, &mut host, 300);
    assert!(has(&out, "Unsaved changes"), "{:?}", texts(&out));
    // the bar lines up with the form's cards (owner at the P10.5.1 preview): the form
    // column, at most `FORM_MAX_WIDTH` wide (design system v2)
    let bar = area_rect(&shell, "settings-dirty-bar").expect("bar area");
    assert!(
        bar.width() > 600.0 && bar.width() <= floorlight_ui::panels::settings::FORM_MAX_WIDTH + 0.5,
        "{bar:?}"
    );
    assert!(bar.max.y <= 900.0 - 16.0 + 0.5, "{bar:?}");
    drain(&s);
    click_label(&mut shell, &mut host, "Save", 400);
    pass(&mut shell, &mut host, 500);
    let sent = drain(&s);
    assert!(
        sent.iter()
            .any(|m| matches!(m, floorlight_protocol::ClientMsg::SetHubSettings(_))),
        "{sent:?}"
    );
}

/// P10.5.1 (preview): on a phone the bar floats above the tab bar, never over it.
#[test]
fn phone_bar_stays_above_the_tab_bar() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (390, 844), vec![], "en");
    _s.send(ServerMsg::Welcome {
        role: Role::Admin,
        house_rev: 1,
        device: None,
    })
    .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Device));
    pass(&mut shell, &mut host, 100);
    // the first field on the narrow page (lower ones sit behind the tab bar)
    click_label(&mut shell, &mut host, "Deutsch", 200);
    pass(&mut shell, &mut host, 300);
    let out = pass(&mut shell, &mut host, 340);
    assert!(shell.ui.settings.is_dirty(), "{:?}", texts(&out));
    let bar = area_rect(&shell, "settings-dirty-bar").expect("bar area");
    let tabs = shell.ui.tab_bar_rect.expect("tab bar");
    assert!(bar.max.y <= tabs.min.y, "bar {bar:?} over tab bar {tabs:?}");
    assert!(bar.width() > 300.0, "{bar:?}");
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

/// Quality Q-UI-3: Save in the closing question saves every dirty form, not only the
/// first, and quits only when nothing is left unsaved.
#[test]
fn save_on_close_saves_every_dirty_tab() {
    let (mut shell, s, mut host) = open(Role::Admin);
    s.send(ServerMsg::HubSettings(hub_settings())).unwrap();
    shell.wake(90, &mut host);
    pass(&mut shell, &mut host, 100);
    drain(&s);
    // a device edit, and (the settings window over the editor switches tabs without
    // asking) a hub edit
    click_label(&mut shell, &mut host, "Important", 120);
    shell.ui.settings.tab = Tab::Hub;
    shell.ui.page_request = Some(Page::Settings(Tab::Hub));
    pass(&mut shell, &mut host, 200);
    click_label(&mut shell, &mut host, "Light", 300);
    assert!(shell.ui.settings.tab_dirty(Tab::Device));
    assert!(shell.ui.settings.tab_dirty(Tab::Hub));

    assert!(!shell.close_requested());
    pass(&mut shell, &mut host, 400);
    click_label(&mut shell, &mut host, "Save", 500);
    pass(&mut shell, &mut host, 600);
    assert_eq!(host.stores, 1, "the device form was saved");
    let sent = drain(&s);
    assert!(
        sent.iter()
            .any(|m| matches!(m, floorlight_protocol::ClientMsg::SetHubSettings(_))),
        "the hub form was saved: {sent:?}"
    );
    assert!(shell.take_quit(), "everything saved: the window closes");
}

/// 1.2.1: the voice's language is picked by name from the engine's own list, the common
/// languages first, and saved with the hub settings as the engine's code.
#[test]
fn voice_language_is_picked_by_name() {
    // tall, so the announcements at the end of the hub tab are on screen
    let (mut shell, s, mut host) = shell_with(minimal_house(), (1440, 3000), vec![], "en");
    s.send(ServerMsg::Welcome {
        role: Role::Admin,
        house_rev: 1,
        device: None,
    })
    .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let mut hub = hub_settings();
    hub.tts_engine = Some("tts.cloud".into());
    hub.tts_voices = vec![floorlight_protocol::TtsVoice {
        engine: "tts.cloud".into(),
        languages: vec!["de-AT".into(), "de-DE".into(), "en-US".into()],
    }];
    s.send(ServerMsg::HubSettings(hub)).unwrap();
    shell.wake(90, &mut host);
    shell.ui.page_request = Some(Page::Settings(Tab::Hub));
    pass(&mut shell, &mut host, 100);
    click_label(&mut shell, &mut host, "Automatic (device language)", 200);
    let out = pass(&mut shell, &mut host, 300);
    let all = texts(&out);
    let at = |s: &str| {
        all.iter()
            .position(|t| t == s)
            .unwrap_or_else(|| panic!("{s}: {all:?}"))
    };
    // English and German lead in their usual country, Austria follows under all languages
    assert!(at("English (United States)") < at("German (Germany)"));
    assert!(at("German (Germany)") < at("All languages"));
    assert!(at("All languages") < at("German (Austria)"));
    assert!(has(&out, "de-AT"), "the code stands beside the name");
    click_label(&mut shell, &mut host, "German (Austria)", 400);
    drain(&s);
    click_label(&mut shell, &mut host, "Save", 500);
    pass(&mut shell, &mut host, 600);
    let saved = drain(&s).into_iter().find_map(|m| match m {
        floorlight_protocol::ClientMsg::SetHubSettings(h) => Some(h),
        _ => None,
    });
    assert_eq!(saved.expect("saved").tts_language.as_deref(), Some("de-AT"));
}
