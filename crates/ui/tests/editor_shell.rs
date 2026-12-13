//! The editor shell (P8.7.1, design spec §5.6): context bar, tool rail and inspector.

mod common;

use common::*;
use floorlight_house::edit::{EditCommand, Hit};
use floorlight_house::{FloorId, OpeningId, WallId};
use floorlight_protocol::{ClientMsg, Role, ServerMsg};
use floorlight_ui::app::page::{NavTarget, Page};
use floorlight_ui::app::shell::Shell;
use floorlight_ui::editor::EditorView;
use floorlight_ui::editor::tools::Tool;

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
    assert!(shell.editor().is_some());
    (shell, server, host)
}

#[test]
fn tool_rail_selects_tool() {
    let (mut shell, _s, mut host) = editor_shell();
    shell.ui_pass_for_test(100, &mut host);
    let stage_left = shell.ui.rail_rect.unwrap_or(egui::Rect::ZERO).max.x;
    let mut t = 200;
    for tool in [
        Tool::Wall,
        Tool::Door,
        Tool::Window,
        Tool::Object,
        Tool::Select,
    ] {
        let r = shell
            .ui
            .editor_chrome
            .tool_rect(tool)
            .unwrap_or_else(|| panic!("no rail button for {tool:?}"));
        assert!(r.min.x >= stage_left, "the tool rail sits inside the stage");
        tap(&mut shell, &mut host, r.center(), t);
        t += 64;
        assert_eq!(shell.editor().unwrap().tool, tool);
    }
}

/// F8: "Add object" closes the selected object's form and shows the whole library, also
/// when the tool is already active; a search field at the top filters it.
#[test]
fn add_object_shows_the_full_library_with_search() {
    use floorlight_house::ObjectId;
    let (mut shell, _s, mut host) = editor_shell();
    shell.ui_pass_for_test(100, &mut host);
    let r = shell
        .ui
        .editor_chrome
        .tool_rect(Tool::Object)
        .expect("object tool");
    let mut t = 200;
    for _ in 0..2 {
        // an object is selected (as after placing one): its form fills the inspector
        shell.editor_mut_for_test().unwrap().selection = Some(Hit::Object(ObjectId::from("lamp1")));
        shell.ui_pass_for_test(t, &mut host);
        tap(&mut shell, &mut host, r.center(), t + 16);
        t += 100;
        let e = shell.editor().unwrap();
        assert_eq!(e.tool, Tool::Object);
        assert_eq!(e.selection, None, "the object's form is closed");
    }
    let out = shell.ui_pass_for_test(t, &mut host);
    let all = texts(&out);
    for expected in ["Library", "Sofa, 3 seats"] {
        assert!(
            all.iter().any(|s| s.contains(expected)),
            "missing {expected:?}: {all:?}"
        );
    }
    // the search keeps only matches
    shell.editor_mut_for_test().unwrap().library_query = "ceiling".into();
    let out = shell.ui_pass_for_test(t + 32, &mut host);
    let all = texts(&out);
    assert!(all.iter().any(|s| s.contains("Ceiling lamp")), "{all:?}");
    assert!(!all.iter().any(|s| s.contains("Sofa, 3 seats")), "{all:?}");
}

/// F7 / F14: an opening's form switches between Door, Window and Double; "Double" makes it
/// a double casement window/patio door and shows the optional second contact sensor, while
/// a single door or window shows only one contact sensor.
#[test]
fn window_form_switches_to_a_double_window() {
    let (mut shell, _s, mut host) = editor_shell();
    shell.editor_mut_for_test().unwrap().selection =
        Some(Hit::Opening(WallId::from("w2"), OpeningId::from("win1")));
    shell.ui_pass_for_test(100, &mut host);
    let out = shell.ui_pass_for_test(132, &mut host);
    assert!(text_pos(&out, "Right contact (optional)").is_none());
    let double = text_pos(&out, "Double").expect("the opening type choice");
    click(&mut shell, &mut host, double, 200);
    let out = shell.ui_pass_for_test(260, &mut host);
    let kind = shell.scene.house.floors[0].walls[1].openings[0].kind;
    assert_eq!(kind, floorlight_house::OpeningKind::DoubleWindow);
    assert!(text_pos(&out, "Contact (left / both)").is_some());
    assert!(text_pos(&out, "Right contact (optional)").is_some());
    assert!(text_pos(&out, "Hinge").is_none());
    // a door shows only one contact sensor and keeps its Hinge choice
    shell.editor_mut_for_test().unwrap().selection =
        Some(Hit::Opening(WallId::from("w1"), OpeningId::from("d1")));
    shell.ui_pass_for_test(300, &mut host);
    let out = shell.ui_pass_for_test(332, &mut host);
    assert!(text_pos(&out, "Right contact (optional)").is_none());
    assert!(text_pos(&out, "Hinge").is_some());
}

#[test]
fn inspector_shows_selected_wall_fields() {
    let (mut shell, _s, mut host) = editor_shell();
    let out = shell.ui_pass_for_test(100, &mut host);
    let empty = texts(&out);
    assert!(
        empty.iter().any(|s| s.contains("Select a wall")),
        "the empty inspector explains itself: {empty:?}"
    );
    shell.editor_mut_for_test().unwrap().selection = Some(Hit::Wall(WallId::from("w1")));
    let out = shell.ui_pass_for_test(132, &mut host);
    let t = texts(&out);
    for expected in ["Wall", "Length", "Thickness", "Height", "5.00 m", "0.240 m"] {
        assert!(
            t.iter().any(|s| s.contains(expected)),
            "missing '{expected}' in the inspector: {t:?}"
        );
    }
    let inspector = shell.ui.editor_chrome.inspector_rect.expect("inspector");
    let len = text_pos(&out, "5.00 m").expect("length value");
    assert!(
        inspector.contains(len),
        "the wall fields sit in the inspector"
    );

    // an opening's form moves into the inspector too (no floating window)
    shell.editor_mut_for_test().unwrap().selection =
        Some(Hit::Opening(WallId::from("w1"), OpeningId::from("d1")));
    let out = shell.ui_pass_for_test(164, &mut host);
    let sill = text_pos(&out, "Sill").expect("opening form");
    assert!(inspector.contains(sill));
}

#[test]
fn context_bar_view_switch_plan_3d_wall() {
    let (mut shell, _s, mut host) = editor_shell();
    let out = shell.ui_pass_for_test(100, &mut host);
    let bar = shell.ui.editor_chrome.bar_rect.expect("context bar");
    let p3d = text_pos(&out, "3D").expect("3D segment");
    assert!(bar.contains(p3d), "the view switch is in the context bar");
    tap(&mut shell, &mut host, p3d, 132);
    assert_eq!(shell.editor().unwrap().view, EditorView::Preview3d);

    let out = shell.ui_pass_for_test(200, &mut host);
    let plan = text_pos(&out, "Plan").expect("Plan segment");
    tap(&mut shell, &mut host, plan, 232);
    assert_eq!(shell.editor().unwrap().view, EditorView::Plan);

    // Wall without a selected wall: a hint, no wall view
    let out = shell.ui_pass_for_test(300, &mut host);
    let wall = text_pos(&out, "Wall").expect("Wall segment");
    tap(&mut shell, &mut host, wall, 332);
    assert!(shell.editor().unwrap().wall_view.is_none());
    assert!(shell.editor().unwrap().message.is_some());

    shell.editor_mut_for_test().unwrap().selection = Some(Hit::Wall(WallId::from("w3")));
    let out = shell.ui_pass_for_test(400, &mut host);
    let wall = text_pos_in(&out, "Wall", bar).expect("Wall segment");
    tap(&mut shell, &mut host, wall, 432);
    assert!(
        shell.editor().unwrap().wall_view.is_some(),
        "Wall opens the selected wall's view"
    );

    // back to Plan closes the wall view
    let out = shell.ui_pass_for_test(500, &mut host);
    let plan = text_pos(&out, "Plan").expect("Plan segment");
    tap(&mut shell, &mut host, plan, 532);
    assert!(shell.editor().unwrap().wall_view.is_none());
}

#[test]
fn save_shows_dirty_state() {
    let (mut shell, server, mut host) = editor_shell();
    let out = shell.ui_pass_for_test(100, &mut host);
    assert!(
        !texts(&out).iter().any(|s| s == "Unsaved"),
        "a clean editor shows no dirty mark"
    );
    drain(&server);
    shell.mark_editor_dirty_for_test();
    let out = shell.ui_pass_for_test(132, &mut host);
    assert!(
        texts(&out).iter().any(|s| s == "Unsaved"),
        "a dirty editor says so in the context bar"
    );
    let bar = shell.ui.editor_chrome.bar_rect.expect("context bar");
    let save = text_pos(&out, "Save").expect("Save button");
    assert!(bar.contains(save));
    tap(&mut shell, &mut host, save, 164);
    assert!(
        drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::SaveHouse { .. })),
        "Save sends the house"
    );
}

#[test]
fn undo_redo_buttons_reach_the_stack() {
    let (mut shell, _s, mut host) = editor_shell();
    shell.ui_pass_for_test(100, &mut host);
    assert!(
        shell.ui.editor_chrome.undo_rect.is_some(),
        "undo is in the context bar"
    );
    // nothing to undo: the button is disabled and changes nothing
    let undo = shell.ui.editor_chrome.undo_rect.unwrap();
    tap(&mut shell, &mut host, undo.center(), 132);
    assert!(!shell.editor().unwrap().dirty);

    // an edit, then the button takes it back
    shell
        .editor_mut_for_test()
        .unwrap()
        .pending
        .push(EditCommand::SetWall {
            floor: FloorId::from("eg"),
            wall: WallId::from("w1"),
            thickness: Some(0.3),
            height: None,
        });
    shell.ui_pass_for_test(200, &mut host);
    shell.ui_pass_for_test(216, &mut host);
    assert!(shell.editor().unwrap().stack.can_undo());
    let undo = shell.ui.editor_chrome.undo_rect.unwrap();
    tap(&mut shell, &mut host, undo.center(), 300);
    assert!(!shell.editor().unwrap().stack.can_undo());
    assert!(shell.editor().unwrap().stack.can_redo());
}

/// At Desktop and Compact sizes the bar's left group (up to the wall thickness) and its
/// right group (dialogs, dirty mark, Save) do not collide, and the tool rail, the inspector
/// and the nav rail stay apart.
#[test]
fn editor_chrome_fits_desktop_and_compact() {
    for size in [(1440, 900), (1000, 700)] {
        let (mut shell, server, mut host) = shell_with(two_floor_house(), size, vec![], "de");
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
        shell.mark_editor_dirty_for_test();
        shell.editor_mut_for_test().unwrap().tool = Tool::Wall;
        let out = shell.ui_pass_for_test(100, &mut host);
        let c = &shell.ui.editor_chrome;
        let bar = c.bar_rect.expect("bar");
        let inspector = c.inspector_rect.expect("inspector");
        let rail = shell.ui.rail_rect.unwrap_or(egui::Rect::ZERO);
        let tools = c.tool_rect(Tool::Object).expect("tool rail");
        assert!(
            bar.min.x >= rail.max.x - 0.5,
            "{size:?}: bar right of the rail"
        );
        assert!(
            disjoint(tools, inspector),
            "{size:?}: tool rail vs inspector"
        );
        assert!(
            tools.min.x >= rail.max.x,
            "{size:?}: tool rail in the stage"
        );
        assert!(
            inspector.min.y >= bar.max.y,
            "{size:?}: inspector below the bar"
        );
        assert!(
            text_pos(&out, "0.115 m").is_some(),
            "{size:?}: thickness shown"
        );
        assert!(
            text_pos(&out, "Ungespeichert").is_some(),
            "{size:?}: dirty pill"
        );
        let (left_end, right_start) = c.bar_groups.expect("bar groups");
        assert!(
            left_end + 8.0 <= right_start,
            "{size:?}: the left group (to x {left_end}) runs into the right one (from x {right_start})"
        );
    }
}

/// On a short bar the dialogs sit in the "more" popover and still work.
#[test]
fn more_popover_reaches_the_dialogs() {
    let (mut shell, server, mut host) = shell_with(two_floor_house(), (1000, 700), vec![], "en");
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
    shell.ui_pass_for_test(100, &mut host);
    let more = shell.ui.editor_chrome.more_rect.expect("more button");
    tap(&mut shell, &mut host, more.center(), 132);
    let out = shell.ui_pass_for_test(200, &mut host);
    for label in ["Floors", "Triggers", "Objects", "Dashboards …", "Import …"] {
        assert!(text_pos(&out, label).is_some(), "'{label}' in the popover");
    }
    let triggers = text_pos(&out, "Triggers").unwrap();
    tap(&mut shell, &mut host, triggers, 232);
    assert!(shell.editor().unwrap().triggers_open);
    assert!(
        !shell.ui.editor_chrome.more_open,
        "a pick closes the popover"
    );
}

/// On open the plan is fitted into the free stage: every corner of the floor lies right of
/// the tool rail, below the context bar and left of the inspector.
#[test]
fn plan_fits_the_free_stage_on_open() {
    let (mut shell, _s, mut host) = editor_shell();
    shell.ui_pass_for_test(100, &mut host);
    shell.ui_pass_for_test(116, &mut host);
    let c = &shell.ui.editor_chrome;
    let bar = c.bar_rect.expect("bar");
    let inspector = c.inspector_rect.expect("inspector");
    let tools = c.tool_rect(Tool::Select).expect("tool rail");
    let e = shell.editor().unwrap();
    let vp = glam::Vec2::new(1440.0, 900.0);
    for &(x, y) in minimal_house().floors[0].nodes.values() {
        let p = e.plan.floor_to_screen(glam::Vec2::new(x, y), vp);
        assert!(p.x > tools.max.x, "{p} left of the tool rail");
        assert!(p.x < inspector.min.x, "{p} under the inspector");
        assert!(p.y > bar.max.y && p.y < 900.0, "{p} outside the stage");
    }
}

/// F11 flow: an LED strip inside a room is hit within 12 px along its polyline; clicking
/// or double-clicking it selects ONLY the strip (never stacked with room settings); double-
/// clicking empty room space clears object selection and opens ONLY the room form.
#[test]
fn clicking_led_strip_in_room_selects_only_the_strip() {
    use floorlight_house::edit::Hit;
    use floorlight_house::{LampKind, Object, ObjectId, ObjectKind};
    let mut house = minimal_house();
    house.floors[0].objects.push(Object {
        appliance: None,
        room_switch: true,
        motion: None,
        power: None,
        id: ObjectId::from("strip1"),
        kind: ObjectKind::Lamp(LampKind::LedStrip),
        pos: (1.0, 2.0, 2.3),
        yaw: 0.0,
        size: (0.03, 0.03, 0.02),
        entity: None,
        overlay: None,
        fov: None,
        device: None,
        points: vec![(1.0, 2.0), (3.0, 2.0)],
        remote: None,
        station: None,
        look: None,
        server: None,
        targets: Vec::new(),
    });
    let (mut shell, server, mut host) = shell_with(house.clone(), (1440, 900), vec![], "de");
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
    shell.ui_pass_for_test(100, &mut host);
    shell.ui_pass_for_test(116, &mut host);

    let vp = glam::Vec2::new(1440.0, 900.0);
    let empty_px = shell
        .editor()
        .unwrap()
        .plan
        .floor_to_screen(glam::Vec2::new(1.5, 1.0), vp);
    let strip_mid_px = shell
        .editor()
        .unwrap()
        .plan
        .floor_to_screen(glam::Vec2::new(2.0, 2.0), vp)
        + glam::Vec2::new(0.0, 6.0);

    // 1. Double-click empty room -> opens ONLY room form
    shell
        .editor_mut_for_test()
        .unwrap()
        .double_click_room(&house, empty_px, vp);
    let out = shell.ui_pass_for_test(200, &mut host);
    assert!(shell.editor().unwrap().room_form.is_some());
    assert!(shell.editor().unwrap().selection.is_none());
    assert!(text_pos(&out, "Raum").is_some(), "room form shown");
    assert!(
        text_pos(&out, "Streifen neu zeichnen").is_none(),
        "no strip form while editing room"
    );

    // 2. Single-click 6 px off the LED strip midpoint -> selects ONLY strip, closes room form
    shell
        .editor_mut_for_test()
        .unwrap()
        .select_at(&house, strip_mid_px, vp);
    let out = shell.ui_pass_for_test(250, &mut host);
    assert_eq!(
        shell.editor().unwrap().selection,
        Some(Hit::Object(ObjectId::from("strip1")))
    );
    assert!(
        shell.editor().unwrap().room_form.is_none(),
        "clicking an object clears room form"
    );
    assert!(
        text_pos(&out, "Streifen neu zeichnen").is_some(),
        "strip inspector shown"
    );
    assert!(
        text_pos(&out, "Raum").is_none(),
        "room form must not appear above strip settings"
    );

    // 3. Double-click on the strip -> strip still wins over room
    shell
        .editor_mut_for_test()
        .unwrap()
        .double_click_room(&house, strip_mid_px, vp);
    let out = shell.ui_pass_for_test(300, &mut host);
    assert_eq!(
        shell.editor().unwrap().selection,
        Some(Hit::Object(ObjectId::from("strip1")))
    );
    assert!(shell.editor().unwrap().room_form.is_none());
    assert!(text_pos(&out, "Raum").is_none());

    // 4. Double-click empty floor -> clears strip selection and opens ONLY room form
    shell
        .editor_mut_for_test()
        .unwrap()
        .double_click_room(&house, empty_px, vp);
    let out = shell.ui_pass_for_test(350, &mut host);
    assert!(shell.editor().unwrap().selection.is_none());
    assert!(shell.editor().unwrap().room_form.is_some());
    assert!(text_pos(&out, "Raum").is_some());
    assert!(text_pos(&out, "Streifen neu zeichnen").is_none());
}

/// ADR 0063: the inspector without a selection runs the plan check; a crossing wall shows
/// up with a button that selects it.
#[test]
fn inspector_runs_the_plan_check() {
    let (mut shell, _s, mut host) = editor_shell();
    let out = shell.ui_pass_for_test(100, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "Plan check"),
        "{:?}",
        texts(&out)
    );
    let f = shell.scene.house.floors[0].clone();
    let mut crossing = f.clone();
    crossing.nodes.insert("x1".into(), (-1.0, 1.0));
    crossing.nodes.insert("x2".into(), (50.0, 1.0));
    crossing.walls.push(floorlight_house::Wall {
        id: "wx".into(),
        from: "x1".into(),
        to: "x2".into(),
        thickness: 0.1,
        height: None,
        openings: vec![],
    });
    let findings = shell
        .editor_mut_for_test()
        .unwrap()
        .plan_findings(&crossing);
    assert!(
        findings
            .iter()
            .any(|f| f.kind == floorlight_house::FindingKind::CrossingWalls),
        "{findings:?}"
    );
    assert!(shell.editor_mut_for_test().unwrap().plan_findings(&f).len() < findings.len());
}
