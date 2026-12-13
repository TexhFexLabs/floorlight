//! The design system's rules (phase 6 plan, Task 6.6.1).

mod common;

use common::*;

/// No colour literal outside `style.rs` and the design system (`src/ds/`), except lines
/// marked `// style-ok: <reason>`.
#[test]
fn no_colour_literals_outside_style() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let pats = [
        "Color32::from_rgb",
        "Color32::from_gray",
        "Color32::WHITE",
        "Color32::BLACK",
        "Color32::from_black_alpha",
    ];
    let mut bad = Vec::new();
    let in_ds = |f: &std::path::Path| f.components().any(|c| c.as_os_str() == "ds");
    for f in files
        .iter()
        .filter(|f| !f.ends_with("style.rs") && !in_ds(f))
    {
        let text = std::fs::read_to_string(f).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for (n, l) in code.lines().enumerate() {
            if pats.iter().any(|p| l.contains(p)) && !l.contains("style-ok") {
                bad.push(format!("{}:{}", f.display(), n + 1));
            }
        }
    }
    assert!(bad.is_empty(), "colour literals: {bad:#?}");
}

/// Design system v2 (ADR 0060): screens use only `ds` components. Raw egui widgets
/// (windows, combo boxes, drag values, plain buttons, selectable labels, headings) are
/// banned outside `src/ds/`, except lines marked `// style-ok: <reason>`.
#[test]
fn no_raw_egui_widgets_outside_ds() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let pats = [
        "egui::Window::new",
        "egui::ComboBox",
        "egui::DragValue",
        "egui::Button::new",
        "egui::Button::selectable",
        ".selectable_label(",
        ".selectable_value(",
        "ui.button(",
        ".small_button(",
        "text_edit_singleline",
        "ui.heading(",
        "ui.checkbox(",
    ];
    let in_ds = |f: &std::path::Path| f.components().any(|c| c.as_os_str() == "ds");
    let mut bad = Vec::new();
    for f in files.iter().filter(|f| !in_ds(f)) {
        let text = std::fs::read_to_string(f).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for (n, l) in code.lines().enumerate() {
            if pats.iter().any(|p| l.contains(p)) && !l.contains("style-ok") {
                bad.push(format!("{}:{}: {}", f.display(), n + 1, l.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "raw egui widgets outside ds: {bad:#?}");
}

/// The viewer chrome's buttons and rail items are at least egui's interact height from the
/// tokens (32 px) at 800×480.
#[test]
fn chrome_buttons_are_tall_enough() {
    use floorlight_ui::app::page::NavTarget;
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (800, 480), vec![], "en");
    settle(&mut shell, &mut host);
    for target in [
        NavTarget::Scene3d,
        NavTarget::Dashboard,
        NavTarget::List,
        NavTarget::Theme,
        NavTarget::Settings,
    ] {
        let r = shell
            .ui
            .nav_rect(target)
            .unwrap_or_else(|| panic!("{target:?}"));
        assert!(r.height() >= 32.0, "{target:?}: {r:?}");
    }
    use floorlight_ui::scene_chrome::SceneTool;
    for tool in [
        SceneTool::ZoomIn,
        SceneTool::ZoomOut,
        SceneTool::North,
        SceneTool::Home,
        SceneTool::Walls,
        SceneTool::Heatmap,
        SceneTool::Layers,
    ] {
        let r = shell
            .ui
            .scene_chrome
            .tool_rect(tool)
            .unwrap_or_else(|| panic!("{tool:?}"));
        assert!(r.height() >= 32.0, "{tool:?}: {r:?}");
    }
    let stack = shell
        .ui
        .scene_chrome
        .floor_stack_rect()
        .expect("floor stack rect");
    assert!(stack.height() >= 32.0, "stack: {stack:?}");
}
