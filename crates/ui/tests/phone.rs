//! The phone layout (P8.8.1, design spec §4.5): at 390×844 nothing leaves the screen, the
//! settings navigate list → detail, and the safe-area insets move the chrome.

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::shell::Shell;

const PHONE: (u32, u32) = (390, 844);

fn phone_shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (mut shell, server, mut host) = shell_with(house_with_objects(""), PHONE, vec![], "de");
    server
        .send(ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

/// Every visible non-overlay area of the last pass, with its rect.
fn area_rects(shell: &Shell) -> Vec<(egui::LayerId, egui::Rect)> {
    shell.egui_ctx().memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order != egui::Order::Background)
            .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
            .collect()
    })
}

/// Text that egui painted outside its clip rect, or outside the screen.
fn clipped_text(out: &egui::FullOutput, screen: egui::Rect) -> Vec<String> {
    fn walk(s: &egui::Shape, clip: egui::Rect, screen: egui::Rect, v: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect();
                let inside = clip.intersect(screen).expand(1.0);
                // a scroll viewport cuts the row at its top or bottom edge, that is
                // scrolling; text cut at the sides is what does not fit
                let cut_sideways = r.left() < inside.left() || r.right() > inside.right();
                if !t.galley.text().trim().is_empty() && cut_sideways && r.intersects(inside) {
                    v.push(format!("{:?} at {r:?}", t.galley.text()));
                }
            }
            egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, clip, screen, v)),
            _ => {}
        }
    }
    let mut v = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, c.clip_rect, screen, &mut v);
    }
    v
}

#[test]
fn phone_390x844_nothing_clipped() {
    let (mut shell, _s, mut host) = phone_shell();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 844.0));
    let mut t = 100;
    for target in [
        NavTarget::Scene3d,
        NavTarget::Dashboard,
        NavTarget::List,
        NavTarget::Settings,
    ] {
        if let Some(r) = shell.ui.nav_rect(target) {
            tap(&mut shell, &mut host, r.center(), t);
        }
        t += 64;
        for _ in 0..3 {
            shell.ui_pass_for_test(t, &mut host);
            t += 16;
        }
        let out = shell.ui_pass_for_test(t, &mut host);
        t += 16;
        let page = shell.ui.page;
        for (layer, r) in area_rects(&shell) {
            assert!(
                screen.expand(0.5).contains_rect(r),
                "{page:?}: area {layer:?} at {r:?} leaves the 390×844 screen"
            );
        }
        let cut = clipped_text(&out, screen);
        assert!(cut.is_empty(), "{page:?}: clipped text {cut:#?}");
    }
    assert!(matches!(shell.ui.page, Page::Settings(_)));
    // every settings tab's page on the phone
    for label in [
        "Dieses Gerät",
        "Home Assistant",
        "Hub",
        "Sicherungen",
        "Sicherungsdatei",
    ] {
        let out = shell.ui_pass_for_test(t, &mut host);
        t += 16;
        let Some(p) = text_pos(&out, label) else {
            panic!("no list row {label}: {:?}", texts(&out));
        };
        tap(&mut shell, &mut host, p, t);
        t += 64;
        let out = shell.ui_pass_for_test(t, &mut host);
        t += 16;
        let cut = clipped_text(&out, screen);
        assert!(cut.is_empty(), "settings {label}: clipped text {cut:#?}");
        for (layer, r) in area_rects(&shell) {
            assert!(
                screen.expand(0.5).contains_rect(r),
                "settings {label}: area {layer:?} at {r:?} leaves the screen"
            );
        }
        let back = text_pos(&out, "Einstellungen").expect("back");
        tap(&mut shell, &mut host, back, t);
        t += 64;
    }
}

#[test]
fn settings_phone_navigates_list_to_detail() {
    let (mut shell, _s, mut host) = phone_shell();
    let r = shell
        .ui
        .nav_rect(NavTarget::Settings)
        .expect("settings tab");
    tap(&mut shell, &mut host, r.center(), 100);
    let out = shell.ui_pass_for_test(200, &mut host);
    let t = texts(&out);
    for item in ["Dieses Gerät", "Home Assistant", "Hub"] {
        assert!(t.iter().any(|s| s == item), "list item {item}: {t:?}");
    }
    assert!(
        !t.iter().any(|s| s.starts_with("Gilt nur für dieses Gerät")),
        "the list shows no tab body"
    );
    let ha = text_pos(&out, "Home Assistant").expect("HA row");
    tap(&mut shell, &mut host, ha, 232);
    let out = shell.ui_pass_for_test(300, &mut host);
    assert_eq!(
        shell.ui.page,
        Page::Settings(floorlight_ui::panels::settings::Tab::HomeAssistant)
    );
    let t = texts(&out);
    assert!(
        t.iter().any(|s| s.starts_with("Die Verbindung des Hubs")),
        "the detail shows the tab: {t:?}"
    );
    let back = text_pos(&out, "Einstellungen").expect("back button");
    tap(&mut shell, &mut host, back, 332);
    let out = shell.ui_pass_for_test(400, &mut host);
    assert!(
        texts(&out).iter().any(|s| s == "Dieses Gerät"),
        "back shows the list again"
    );
}

/// On the phone the list rows are cards: full width, two lines, the switch inside, no
/// "Show in 3D" button (a tap on the card does that).
#[test]
fn list_rows_are_cards_on_the_phone() {
    let (mut shell, server, mut host) = phone_shell();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![(
                eref("light.demo"),
                state("on", &[("friendly_name", "Stehlampe")]),
            )],
        })
        .unwrap();
    shell.wake(50, &mut host);
    let r = shell.ui.nav_rect(NavTarget::List).expect("list tab");
    tap(&mut shell, &mut host, r.center(), 100);
    let out = shell.ui_pass_for_test(200, &mut host);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 844.0));
    let row = shell.ui.objects.row_rect("lamp1").expect("lamp row");
    assert!(row.width() >= 320.0, "{row:?}");
    assert!(row.height() >= 56.0, "two lines: {row:?}");
    let sw = shell.ui.objects.switch_rect("lamp1").expect("switch");
    assert!(row.contains_rect(sw), "the switch sits in the card");
    assert!(
        !texts(&out).iter().any(|s| s == "In 3D zeigen"),
        "no Show-in-3D button on the phone"
    );
    let cut = clipped_text(&out, screen);
    assert!(cut.is_empty(), "{cut:#?}");
}

/// D23: the safe-area insets (the iPhone's notch and home bar) push the header down and
/// the tab bar up.
#[test]
fn insets_shift_tab_bar() {
    let (mut shell, _s, mut host) = phone_shell();
    shell.ui_pass_for_test(100, &mut host);
    let bar0 = shell.ui.tab_bar_rect.expect("tab bar");
    assert!((bar0.max.y - 844.0).abs() < 0.5, "{bar0:?}");
    shell.set_insets(floorlight_ui::app::shell::Insets {
        top: 47.0,
        right: 0.0,
        bottom: 34.0,
        left: 0.0,
    });
    shell.ui_pass_for_test(132, &mut host);
    let bar = shell.ui.tab_bar_rect.expect("tab bar");
    let header = shell.ui.header_rect.expect("header");
    assert!((bar.max.y - (844.0 - 34.0)).abs() < 0.5, "{bar:?}");
    assert!(header.min.y >= 47.0 - 0.5, "{header:?}");
}
