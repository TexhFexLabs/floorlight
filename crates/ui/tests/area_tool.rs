//! The area tool (P9.4, ADR 0051): click corners like the wall tool, close on the first
//! point or with Enter, Esc cancels; the result is an outdoor room without walls.

mod common;

use common::*;
use floorlight_house::edit::EditCommand;
use floorlight_house::snap::SnapOpts;
use floorlight_house::{FloorId, House, from_ron_str};
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::shell::Shell;
use floorlight_ui::app::shell::{Key, Modifiers};
use floorlight_ui::editor::tools::{AreaTool, Tool};
use floorlight_ui::editor::{Editor, EditorView};
use glam::Vec2;

fn floor() -> floorlight_house::Floor {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
        .unwrap()
        .floors
        .remove(0)
}

const OPTS: SnapOpts = SnapOpts {
    radius_m: 0.12,
    grid_m: 0.10,
    enabled: true,
};

#[test]
fn click_corners_and_close_on_the_first_point() {
    let f = floor();
    let mut t = AreaTool::default();
    assert_eq!(t.click(&f, Vec2::new(0.03, 0.02), OPTS), None); // n1
    assert_eq!(t.click(&f, Vec2::new(5.01, -0.02), OPTS), None); // n2
    assert_eq!(t.click(&f, Vec2::new(5.02, -2.47), OPTS), None); // grid
    assert_eq!(t.click(&f, Vec2::new(0.04, -2.52), OPTS), None);
    assert_eq!(t.points.len(), 4);
    let closed = t.click(&f, Vec2::new(0.05, 0.05), OPTS).expect("closed");
    let want = [(0.0, 0.0), (5.0, 0.0), (5.0, -2.5), (0.0, -2.5)];
    assert_eq!(closed.len(), 4);
    for (got, want) in closed.iter().zip(want) {
        assert!(
            Vec2::from(*got).distance(Vec2::from(want)) < 1e-4,
            "{closed:?}"
        );
    }
    assert!(t.points.is_empty(), "closing resets the tool");
}

#[test]
fn enter_closes_from_three_points_and_esc_cancels() {
    let f = floor();
    let mut t = AreaTool::default();
    t.click(&f, Vec2::new(7.0, 0.0), OPTS);
    t.click(&f, Vec2::new(9.0, 0.0), OPTS);
    assert_eq!(t.close(), None, "two points are no area");
    assert_eq!(t.points.len(), 2, "and the points stay");
    t.click(&f, Vec2::new(9.0, 2.0), OPTS);
    assert_eq!(t.close().map(|p| p.len()), Some(3));
    t.click(&f, Vec2::new(7.0, 0.0), OPTS);
    t.cancel();
    assert!(t.points.is_empty());
}

#[test]
fn the_preview_runs_from_the_last_corner_to_the_cursor() {
    let f = floor();
    let mut t = AreaTool::default();
    assert_eq!(t.preview(&f, Vec2::new(1.0, 1.0), OPTS), None);
    t.click(&f, Vec2::new(7.0, 0.0), OPTS);
    let (a, b) = t.preview(&f, Vec2::new(8.02, 0.01), OPTS).unwrap();
    assert_eq!(a, Vec2::new(7.0, 0.0));
    assert!(b.distance(Vec2::new(8.0, 0.0)) < 1e-5);
}

const VP: Vec2 = Vec2::new(800.0, 600.0);

/// Closing an area asks for its name like a new room; the default is "Outdoor area k".
#[test]
fn closing_asks_for_a_name_and_adds_an_area() {
    let mut h: House = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut e = Editor::new(&h, VP);
    e.set_tool(Tool::Area);
    for p in [(0.0, 0.0), (5.0, 0.0), (5.0, -2.5), (0.0, -2.5), (0.0, 0.0)] {
        let px = e.plan.floor_to_screen(Vec2::from(p), VP);
        e.area_click(&h, px, VP);
    }
    let prompt = e.room_prompt.as_ref().expect("a name prompt");
    assert_eq!(prompt.area.len(), 4);
    assert_eq!(prompt.number, 1, "the first outdoor area");
    let cmd = e.confirm_room("Outdoor area 1").expect("an edit");
    let EditCommand::AddArea { name, points, .. } = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(name, "Outdoor area 1");
    assert_eq!(points.len(), 4);
    assert!(e.apply(&mut h, cmd).is_some());
    assert!(h.floors[0].rooms[1].outdoor);
}

/// An admin shell with the editor open through the rail.
fn editor_shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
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
        .expect("editor rail item");
    click(&mut shell, &mut host, r.center(), 64);
    assert_eq!(shell.ui.page, Page::Editor);
    (shell, server, host)
}

/// The flow (P9.4): pick the area tool on the rail, click four corners in the plan, close
/// it with Enter, name it, then switch it indoors and back with the inspector's
/// Outdoors switch; undo reaches every step.
#[test]
fn draw_close_and_toggle_an_area() {
    let (mut shell, _s, mut host) = editor_shell();
    shell.ui_pass_for_test(100, &mut host);
    let r = shell
        .ui
        .editor_chrome
        .tool_rect(Tool::Area)
        .expect("an area tool on the rail");
    tap(&mut shell, &mut host, r.center(), 200);
    assert_eq!(shell.editor().unwrap().tool, Tool::Area);
    assert_eq!(shell.editor().unwrap().view, EditorView::Plan);
    let vp = Vec2::new(1440.0, 900.0);
    let mut t = 300;
    for p in [(0.0, 0.0), (5.0, 0.0), (5.0, -2.0), (0.0, -2.0)] {
        let px = shell
            .editor()
            .unwrap()
            .plan
            .floor_to_screen(Vec2::from(p), vp);
        // through the shell's pointer routing, like a mouse on the plan
        let at = egui::pos2(px.x, px.y);
        mouse_drag(&mut shell, &mut host, at, at, t);
        t += 800;
    }
    assert_eq!(shell.editor().unwrap().area.points.len(), 4);
    shell.key(Key::Enter, false, false, t, &mut host);
    let e = shell.editor_mut_for_test().unwrap();
    assert!(e.area.points.is_empty());
    let cmd = e.confirm_room("Terrace").expect("the name prompt was open");
    e.pending.push(cmd);
    shell.ui_pass_for_test(t + 16, &mut host);
    let house = &shell.scene.house;
    let f = &house.floors[0];
    let terrace = f.rooms.iter().find(|r| r.name == "Terrace").expect("added");
    assert!(terrace.outdoor);
    assert_eq!(f.walls.len(), 4, "no walls");
    let id = terrace.id.clone();

    // the inspector's Outdoors switch
    shell.editor_mut_for_test().unwrap().room_form =
        Some(floorlight_ui::editor::room_form::RoomForm {
            floor: FloorId::from("eg"),
            room: id.clone(),
            name: "Terrace".into(),
            outdoor_rect: None,
        });
    shell.ui_pass_for_test(t + 32, &mut host);
    let out = shell.ui_pass_for_test(t + 48, &mut host);
    assert!(
        texts(&out).iter().any(|s| s == "Outdoors"),
        "{:?}",
        texts(&out)
    );
    let switch = shell
        .editor()
        .unwrap()
        .room_form
        .as_ref()
        .and_then(|f| f.outdoor_rect)
        .expect("the switch was drawn");
    click(&mut shell, &mut host, switch.center(), t + 64);
    shell.ui_pass_for_test(t + 80, &mut host);
    let room = |shell: &Shell| {
        shell.scene.house.floors[0]
            .rooms
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .outdoor
    };
    assert!(!room(&shell), "switched indoors");
    let z = Key::Char("z");
    shell.set_modifiers(
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        &mut host,
    );
    shell.key(z, false, false, t + 96, &mut host);
    assert!(room(&shell), "undo: outdoors again");
    shell.key(z, false, false, t + 112, &mut host);
    assert!(
        !shell.scene.house.floors[0].rooms.iter().any(|r| r.id == id),
        "undo: the area is gone"
    );
}
