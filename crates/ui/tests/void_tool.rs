//! 1.3 floor openings: pick the void tool on the editor rail, click four corners inside a
//! room, close on the first: the room's slab gets a hole; Enter closes too; undo removes it.

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::shell::{Key, Modifiers};
use floorlight_ui::editor::tools::Tool;
use glam::Vec2;

#[test]
fn draw_a_stairwell_and_undo_it() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    server
        .send(ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let r = shell
        .ui
        .nav_rect(NavTarget::Editor)
        .expect("editor nav item");
    click(&mut shell, &mut host, r.center(), 64);
    assert_eq!(shell.ui.page, Page::Editor);
    shell.ui_pass_for_test(100, &mut host);
    let r = shell
        .ui
        .editor_chrome
        .tool_rect(Tool::Void)
        .expect("a void tool on the rail");
    tap(&mut shell, &mut host, r.center(), 200);
    assert_eq!(shell.editor().unwrap().tool, Tool::Void);
    let vp = Vec2::new(1440.0, 900.0);
    let mut t = 300;
    for p in [(1.0, 1.0), (2.0, 1.0), (2.0, 3.0), (1.0, 3.0)] {
        let px = shell
            .editor()
            .unwrap()
            .plan
            .floor_to_screen(Vec2::from(p), vp);
        let at = egui::pos2(px.x, px.y);
        mouse_drag(&mut shell, &mut host, at, at, t);
        t += 800;
    }
    shell.key(Key::Enter, false, false, t, &mut host);
    shell.ui_pass_for_test(t + 16, &mut host);
    let voids = &shell.scene.house.floors[0].voids;
    assert_eq!(voids.len(), 1, "the opening was added");
    assert_eq!(voids[0].points.len(), 4);
    assert!(
        shell.editor().unwrap().area.points.is_empty(),
        "the corners are cleared"
    );
    shell.set_modifiers(
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        &mut host,
    );
    shell.key(Key::Char("z"), false, false, t + 32, &mut host);
    shell.ui_pass_for_test(t + 48, &mut host);
    assert!(shell.scene.house.floors[0].voids.is_empty(), "undone");
}
