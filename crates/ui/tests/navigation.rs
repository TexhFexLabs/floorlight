//! Navigation rail, header, phone tab bar, theme popover and editor leave guard (P8.3.1).

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::panels::settings::Tab;

fn welcome(server: &floorlight_core::ServerEnd, role: Role) {
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
}

#[test]
fn rail_switches_pages() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);

    assert_eq!(shell.ui.page, Page::Scene3d);
    assert!(
        area_rect(&shell, "viewer-page-tabs").is_none(),
        "old 3D/Dashboard pill must be gone"
    );
    assert!(
        area_rect(&shell, "settings-button").is_none(),
        "old settings gear button must be gone"
    );

    let dash_r = shell
        .ui
        .nav_rect(NavTarget::Dashboard)
        .expect("dashboard rail item");
    click(&mut shell, &mut host, dash_r.center(), 64);
    assert_eq!(shell.ui.page, Page::Dashboard);

    let list_r = shell.ui.nav_rect(NavTarget::List).expect("list rail item");
    click(&mut shell, &mut host, list_r.center(), 80);
    assert_eq!(shell.ui.page, Page::List);

    let settings_r = shell
        .ui
        .nav_rect(NavTarget::Settings)
        .expect("settings rail item");
    click(&mut shell, &mut host, settings_r.center(), 96);
    assert_eq!(shell.ui.page, Page::Settings(Tab::Device));

    let editor_r = shell
        .ui
        .nav_rect(NavTarget::Editor)
        .expect("editor rail item");
    click(&mut shell, &mut host, editor_r.center(), 112);
    assert_eq!(shell.ui.page, Page::Editor);
    assert!(shell.editor().is_some());

    let scene_r = shell.ui.nav_rect(NavTarget::Scene3d).expect("3d rail item");
    click(&mut shell, &mut host, scene_r.center(), 128);
    assert_eq!(shell.ui.page, Page::Scene3d);
    assert!(shell.editor().is_none());
}

#[test]
fn editor_item_hidden_for_viewer_and_kiosk() {
    // Viewer: no editor item
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Viewer);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert!(
        shell.ui.nav_rect(NavTarget::Editor).is_none(),
        "viewer must not see Editor in the rail"
    );

    // Admin in kiosk without touch editor: no editor item
    let (mut shell, server, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    shell.ui.kiosk = true;
    shell.ui.touch_editor = false;
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert!(
        shell.ui.nav_rect(NavTarget::Editor).is_none(),
        "kiosk without touch editor must not see Editor in the rail"
    );

    // Admin in kiosk WITH touch editor: editor item is shown
    shell.ui.touch_editor = true;
    settle(&mut shell, &mut host);
    assert!(
        shell.ui.nav_rect(NavTarget::Editor).is_some(),
        "kiosk with touch editor should show Editor in the rail"
    );
}

#[test]
fn phone_shows_tab_bar_not_rail() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (390, 844), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);

    assert!(
        shell.ui.rail_rect.is_none(),
        "phone must not render the left rail"
    );
    let bar = shell
        .ui
        .tab_bar_rect
        .expect("phone must render bottom tab bar");
    assert!(bar.min.y > 700.0, "tab bar should sit at bottom: {bar:?}");

    let dash_r = shell
        .ui
        .nav_rect(NavTarget::Dashboard)
        .expect("dashboard tab");
    click(&mut shell, &mut host, dash_r.center(), 64);
    assert_eq!(shell.ui.page, Page::Dashboard);
}

/// Design system v2: Compact (kiosk 800 × 480) has no rail; the navigation tabs sit under
/// the header and every page is reachable.
#[test]
fn compact_has_navigation_tabs() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert!(shell.ui.rail_rect.is_none());
    let header = shell.ui.header_rect.expect("header");
    for t in [
        NavTarget::Scene3d,
        NavTarget::Dashboard,
        NavTarget::List,
        NavTarget::Settings,
    ] {
        let r = shell.ui.nav_rect(t).expect("tab");
        assert!(
            r.max.y <= header.max.y + 0.5 && r.max.x <= 800.0,
            "{t:?} {r:?}"
        );
    }
}

#[test]
fn theme_popover_switches_theme_live() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);

    assert!(
        floorlight_ui::ds::tokens(shell.egui_ctx()).dark,
        "starts in a dark theme"
    );
    let theme_btn = shell
        .ui
        .nav_rect(NavTarget::Theme)
        .expect("theme rail button");
    click(&mut shell, &mut host, theme_btn.center(), 64);
    settle(&mut shell, &mut host);

    let papier_r = shell
        .ui
        .theme_popover_rect("Papier")
        .expect("Papier row in theme popover");
    click(&mut shell, &mut host, papier_r.center(), 96);
    settle(&mut shell, &mut host);

    assert!(
        !floorlight_ui::ds::tokens(shell.egui_ctx()).dark,
        "clicking Papier switches the active tokens to light live"
    );
}

#[test]
fn leaving_editor_with_changes_asks() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);

    let editor_r = shell
        .ui
        .nav_rect(NavTarget::Editor)
        .expect("editor rail item");
    click(&mut shell, &mut host, editor_r.center(), 64);
    assert_eq!(shell.ui.page, Page::Editor);
    assert!(shell.editor().is_some());

    // Mark the editor dirty
    shell.mark_editor_dirty_for_test();

    // Try to navigate to Dashboard via rail
    let dash_r = shell
        .ui
        .nav_rect(NavTarget::Dashboard)
        .expect("dashboard rail item");
    click(&mut shell, &mut host, dash_r.center(), 96);
    settle(&mut shell, &mut host);

    // Must still be in Editor and show the confirmation prompt
    assert_eq!(shell.ui.page, Page::Editor);
    assert!(shell.editor().is_some());
    assert!(
        shell.ui.leave_editor_prompt.is_some(),
        "dirty editor must ask before leaving"
    );
    let out = shell.ui_pass_for_test(112, &mut host);
    let t = texts(&out);
    assert!(
        t.iter().any(|s| s.contains("Unsaved changes")),
        "prompt title missing: {t:?}"
    );
}

/// P8.3.4: the auth-failed banner sits at the top centre of the stage and its action opens
/// Settings → Home Assistant.
#[test]
fn auth_failed_banner_links_settings_ha() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    server
        .send(ServerMsg::ConnectionState(
            floorlight_protocol::ConnectionState::AuthFailed,
        ))
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    let banner = area_rect(&shell, "connection-banner").expect("banner area");
    let header = shell.ui.header_rect.expect("header");
    assert!(banner.min.y >= header.max.y, "{banner:?}");
    let stage_mid = 1440.0 * 0.5;
    assert!(
        (banner.center().x - stage_mid).abs() < 2.0,
        "centred on the stage"
    );
    let at = text_pos(&out, "Open settings").expect("banner action");
    click(&mut shell, &mut host, at, 64);
    shell.ui_pass_for_test(80, &mut host);
    assert_eq!(shell.ui.page, Page::Settings(Tab::HomeAssistant));
}

/// ADR 0061: back (Esc on an empty screen, browser back, the mouse's back button) walks
/// the pages back the way the user came, and a modal keeps it.
#[test]
fn back_walks_the_page_history() {
    use floorlight_ui::app::shell::Key;
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let go = |shell: &mut floorlight_ui::app::shell::Shell, host: &mut FakeHost, t, now| {
        let r = shell.ui.nav_rect(t).expect("nav item");
        click(shell, host, r.center(), now);
    };
    go(&mut shell, &mut host, NavTarget::Dashboard, 64);
    go(&mut shell, &mut host, NavTarget::List, 80);
    assert_eq!(shell.ui.page, Page::List);
    assert!(shell.key(Key::Escape, false, false, 100, &mut host));
    assert_eq!(shell.ui.page, Page::Dashboard);
    assert!(shell.go_back(120, &mut host));
    assert_eq!(shell.ui.page, Page::Scene3d);
    assert!(
        !shell.go_back(140, &mut host),
        "nothing before the first page"
    );

    go(&mut shell, &mut host, NavTarget::Dashboard, 160);
    shell.ui.leave_prompt = Some(floorlight_ui::app::shell::LeaveTarget::Quit);
    assert!(!shell.go_back(180, &mut host), "a modal keeps the back");
    assert_eq!(shell.ui.page, Page::Dashboard);
}

/// ADR 0061: a deep link opens its page once the house is there.
#[test]
fn deep_link_opens_its_page() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.open_deep_link(floorlight_core::deeplink::DeepLink::parse("?page=dashboard").unwrap());
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.page, Page::Dashboard);
    assert!(
        shell.go_back(100, &mut host),
        "back returns to the start page"
    );
    assert_eq!(shell.ui.page, Page::Scene3d);
}

/// Design system v2: the header's Home Assistant chip opens the connection popover (the
/// rail's connection dot is gone), with the way to the HA settings and pairing.
#[test]
fn ha_chip_opens_the_connection_popover() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let chip = shell.ui.nav_rect(NavTarget::Connection).expect("HA chip");
    click(&mut shell, &mut host, chip.center(), 64);
    assert!(shell.ui.conn_popover_open);
    let out = shell.ui_pass_for_test(96, &mut host);
    assert!(
        text_pos(&out, "Pair a device").is_some(),
        "{:?}",
        texts(&out)
    );
}

/// Phase 11 review C1: a tap on the scrim of a dialog without a close flag (the leave
/// prompt) does not bury the dialog under its own scrim; its buttons still work.
#[test]
fn a_scrim_tap_keeps_the_dialog_on_top() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    shell.ui.leave_prompt = Some(floorlight_ui::app::shell::LeaveTarget::Page(
        Page::Dashboard,
    ));
    shell.ui_pass_for_test(40, &mut host);
    tap(&mut shell, &mut host, egui::pos2(30.0, 880.0), 60);
    let out = shell.ui_pass_for_test(120, &mut host);
    let discard = text_pos(&out, "Discard").expect("the prompt is still drawn");
    tap(&mut shell, &mut host, discard, 140);
    shell.ui_pass_for_test(200, &mut host);
    assert!(shell.ui.leave_prompt.is_none(), "the button answered");
}

/// Phase 11 review I1: Esc closes the top layer only; the page under a dialog stays.
#[test]
fn esc_closes_the_top_layer_only() {
    use floorlight_ui::app::shell::Key;
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let dash = shell.ui.nav_rect(NavTarget::Dashboard).expect("tab");
    click(&mut shell, &mut host, dash.center(), 40);
    assert_eq!(shell.ui.page, Page::Dashboard);
    let _ = shell.ui.dashboard_setup.open(None);
    shell.ui_pass_for_test(80, &mut host);
    shell.ui_pass_for_test(96, &mut host);
    // the shell leaves Esc to the dialog
    assert!(!shell.key(Key::Escape, false, false, 100, &mut host));
    // back (browser, Android) closes the dialog, not the page
    assert!(shell.go_back(120, &mut host));
    shell.ui_pass_for_test(140, &mut host);
    shell.ui_pass_for_test(160, &mut host);
    assert!(!shell.ui.dashboard_setup.open, "the dialog closed");
    assert_eq!(shell.ui.page, Page::Dashboard, "the page stayed");
}

/// Plan P11.U.2: on a phone, back walks Settings detail → Settings list → the page before.
#[test]
fn phone_settings_back_goes_detail_list_page() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (390, 844), vec![], "en");
    welcome(&server, Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let dash = shell.ui.nav_rect(NavTarget::Dashboard).expect("tab");
    click(&mut shell, &mut host, dash.center(), 40);
    shell.ui.page_request = Some(Page::Settings(Tab::Device));
    shell.ui_pass_for_test(60, &mut host);
    shell.ui.settings.phone_detail = true;
    shell.ui_pass_for_test(80, &mut host);
    assert!(shell.go_back(100, &mut host));
    assert!(!shell.ui.settings.phone_detail, "detail → list");
    assert!(shell.ui.page.is_settings());
    assert!(shell.go_back(120, &mut host));
    assert_eq!(shell.ui.page, Page::Dashboard, "list → the page before");
}
