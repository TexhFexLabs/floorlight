//! A phone at 390×844 (design system v2, owner E7): on every page nothing leaves the
//! screen, no text runs across the screen edge, and every control is a 44-px touch
//! target. The same checks as the kiosk test, at the phone's size.

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::NavTarget;
use floorlight_ui::app::shell::Shell;

const PHONE: (u32, u32) = (390, 844);

fn phone_shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let (mut shell, server, mut host) = shell_with(
        house_with_objects(""),
        PHONE,
        vec![(
            eref("light.demo"),
            state("on", &[("friendly_name", "Stehlampe")]),
        )],
        "de",
    );
    shell.ui.last_touch = true;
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

fn screen() -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 844.0))
}

/// The visible, enabled, clickable or draggable widgets of the last pass (no overlays,
/// no scroll areas, no panel or page bodies).
fn controls(shell: &Shell) -> Vec<egui::WidgetRect> {
    shell.egui_ctx().viewport(|v| {
        v.this_pass
            .widgets
            .layers()
            .filter(|(l, _)| l.order != egui::Order::Background)
            .flat_map(|(_, ws)| ws.iter().copied())
            .filter(|w| w.visible && w.enabled)
            .filter(|w| w.sense.senses_click() || w.sense.senses_drag())
            // bodies and backdrops (they take the pointer, they are not targets)
            .filter(|w| w.rect.width() < 400.0 && w.rect.height() < 300.0)
            .collect()
    })
}

fn visit_pages(mut check: impl FnMut(&mut Shell, &mut FakeHost, &str, u64)) {
    let (mut shell, _s, mut host) = phone_shell();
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
        check(&mut shell, &mut host, &format!("{target:?}"), t);
        t += 64;
    }
}

/// Text that egui painted across the screen edge, or across a clip rect that is not a
/// scroll area's (rows half scrolled out of a list are fine: the list clips them on
/// purpose; design system v2 pages scroll).
fn clipped_text(out: &egui::FullOutput) -> Vec<String> {
    fn walk(s: &egui::Shape, clip: egui::Rect, v: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect();
                let scrolls = clip.height() < screen().height() - 1.0
                    && clip.width() > 0.5 * screen().width();
                let inside = if scrolls {
                    screen().expand(1.0)
                } else {
                    clip.intersect(screen()).expand(1.0)
                };
                if !t.galley.text().trim().is_empty()
                    && !inside.contains_rect(r)
                    && r.intersects(inside)
                {
                    v.push(format!("{:?} at {r:?}", t.galley.text()));
                }
            }
            egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, clip, v)),
            _ => {}
        }
    }
    let mut v = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, c.clip_rect, &mut v);
    }
    v
}

#[test]
fn phone_390x844_nothing_clipped() {
    visit_pages(|shell, host, page, t| {
        let out = shell.ui_pass_for_test(t, host);
        let cut = clipped_text(&out);
        assert!(cut.is_empty(), "{page}: clipped text {cut:#?}");
        let areas: Vec<_> = shell.egui_ctx().memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|l| l.order != egui::Order::Background)
                .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
                .collect()
        });
        for (layer, r) in areas {
            assert!(
                screen().expand(0.5).contains_rect(r),
                "{page}: area {layer:?} at {r:?} leaves the 390×844 screen"
            );
        }
        for w in controls(shell) {
            assert!(
                screen().expand(0.5).contains_rect(w.rect),
                "{page}: control {:?} at {:?} leaves the screen",
                w.id,
                w.rect
            );
        }
    });
}

#[test]
fn all_interactive_rects_ge_44_at_touch() {
    let mut small = Vec::new();
    visit_pages(|shell, host, page, t| {
        shell.ui_pass_for_test(t, host);
        for w in controls(shell) {
            let r = w.interact_rect;
            if r.width() < 43.5 || r.height() < 43.5 {
                small.push(format!("{page}: {:?} {r:?}", w.id));
            }
        }
    });
    assert!(
        small.is_empty(),
        "controls under 44 px:\n{}",
        small.join("\n")
    );
}
