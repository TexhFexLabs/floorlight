//! The editor's shell (P8.7.1, design spec §5.6): the context bar on top, the tool rail on
//! the left of the stage and the inspector panel on the right.

use egui::{Align2, Rect, Ui, pos2, vec2};
use floorlight_house::edit::{EditCommand, Hit};
use floorlight_house::{House, WallId};

use super::tools::Tool;
use super::{Editor, EditorScope, EditorView};
use crate::I18n;
use crate::ds::icon::Icon;
use crate::ds::layout::Breakpoint;
use crate::ds::surfaces::{Pill, Popover, paint_glass};
use crate::ds::text::{self, Weight, font};
use crate::ds::widgets::{Button, ButtonKind, ButtonSize, IconButton, Segmented, Stepper};

/// The inspector's width (logical px).
pub const INSPECTOR_W: f32 = 300.0;
/// Below this bar width the context bar folds its dialogs into "more".
const COMPACT_BAR_W: f32 = 1120.0;
/// The gap between the stage edge and the glass surfaces.
const GAP: f32 = 12.0;

/// Last-frame rects of the editor chrome (popovers anchor on them; tests read them).
#[derive(Default)]
pub struct EditorChromeState {
    tool_rects: Vec<(Tool, Rect)>,
    pub bar_rect: Option<Rect>,
    pub inspector_rect: Option<Rect>,
    pub undo_rect: Option<Rect>,
    /// The "more" button below Desktop and whether its popover is open.
    pub more_rect: Option<Rect>,
    pub more_open: bool,
    /// Where the bar's left group ends and its right group starts (x).
    pub bar_groups: Option<(f32, f32)>,
}

impl EditorChromeState {
    /// The rail button of `tool` from the last pass.
    pub fn tool_rect(&self, tool: Tool) -> Option<Rect> {
        self.tool_rects
            .iter()
            .find(|(t, _)| *t == tool)
            .map(|(_, r)| *r)
    }
}

/// What the context bar asked for this frame.
#[derive(Default)]
pub struct BarOut {
    pub touch_pin: bool,
    pub save_view: bool,
    pub import: bool,
    pub dashboards: bool,
    /// The object list (P7.6.4).
    pub list: bool,
    pub undo: bool,
    pub redo: bool,
    pub save: bool,
    /// Another floor to edit.
    pub floor: Option<usize>,
}

/// The three views of the context bar's switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewChoice {
    Plan,
    Preview3d,
    Wall,
}

/// The wall the selection belongs to (a wall or one of its openings).
fn selected_wall(e: &Editor) -> Option<WallId> {
    match &e.selection {
        Some(Hit::Wall(w) | Hit::Opening(w, _)) => Some(w.clone()),
        _ => None,
    }
}

impl Editor {
    /// The context bar's view switch: Plan and 3D set the view and close the wall view; Wall
    /// opens the selected wall's view or says that a wall is needed.
    fn choose_view(&mut self, house: &House, choice: ViewChoice) {
        match choice {
            ViewChoice::Plan => {
                self.wall_view = None;
                self.view = EditorView::Plan;
            }
            ViewChoice::Preview3d => {
                self.wall_view = None;
                self.view = EditorView::Preview3d;
            }
            ViewChoice::Wall => match selected_wall(self) {
                Some(w) => {
                    self.view = EditorView::Plan;
                    self.open_wall_view(house, w);
                }
                None => self.message = Some("editor-wall-view-needs-wall".into()),
            },
        }
    }
}

/// The short label of a floor in the context bar's floor switch.
fn floor_label(f: &floorlight_house::Floor) -> String {
    crate::scene_chrome::short_floor_label(f)
}

/// The context bar (top of the stage): floor, view, undo/redo, the wall thickness, the
/// editor's dialogs and Save with the dirty state.
pub fn context_bar(
    root: &mut Ui,
    state: &mut EditorChromeState,
    i18n: &I18n,
    e: &mut Editor,
    house: &House,
    pin: bool,
) -> BarOut {
    let mut out = BarOut::default();
    let t = crate::ds::tokens(root.ctx());
    let full = e.scope == EditorScope::Full;
    let h = t.touch(36.0) + 2.0 * 10.0;
    // on a short bar the dialogs fold into a "more" popover, and the floors dialog and
    // the thickness label go too (measured: the full bar needs about 1010 px)
    let compact = root.available_rect_before_wrap().width() < COMPACT_BAR_W;
    let mut actions: Vec<(BarAction, Icon, std::borrow::Cow<'_, str>, bool)> = vec![
        (
            BarAction::Triggers,
            Icon::Zap,
            i18n.t("triggers-title"),
            e.triggers_open,
        ),
        (BarAction::List, Icon::List, i18n.t("list-button"), false),
        (
            BarAction::Dashboards,
            Icon::LayoutGrid,
            i18n.t("dash-setup-button"),
            false,
        ),
        (
            BarAction::Import,
            Icon::Upload,
            i18n.t("import-button"),
            false,
        ),
    ];
    if compact && full {
        actions.insert(
            0,
            (
                BarAction::Floors,
                Icon::Layers,
                i18n.t("floors-title"),
                e.floors_open,
            ),
        );
    }
    if pin {
        actions.push((
            BarAction::TouchPin,
            Icon::Lock,
            i18n.t("editor-touch-pin"),
            false,
        ));
    }
    if e.view == EditorView::Preview3d {
        actions.push((BarAction::SaveView, Icon::Eye, i18n.t("views-save"), false));
    }
    let mut picked: Option<BarAction> = None;
    egui::Panel::top("editor-bar")
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .exact_size(h)
        .show(root, |ui| {
            let rect = ui.max_rect();
            state.bar_rect = Some(rect);
            let p = ui.painter();
            p.rect_filled(rect, 0.0, t.panel);
            p.hline(
                rect.x_range(),
                rect.max.y - 0.5,
                egui::Stroke::new(1.0, t.line),
            );
            let inner = rect.shrink2(vec2(16.0, 10.0));
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let ui = &mut row;
            ui.spacing_mut().item_spacing.x = 8.0;

            // floor switch and the floors dialog
            if house.floors.len() > 1 {
                let names: Vec<String> = house.floors.iter().map(floor_label).collect();
                let opts: Vec<(usize, &str)> = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (i, n.as_str()))
                    .collect();
                let mut floor = e.floor;
                if Segmented::new("editor-floor", &mut floor, &opts)
                    .show(ui)
                    .changed()
                {
                    out.floor = Some(floor);
                }
            } else if let Some(f) = house.floors.get(e.floor) {
                ui.label(text::body(f.name.as_str(), &t));
            }
            if full && !compact {
                let tip = i18n.t("floors-title");
                if IconButton::new(Icon::Layers)
                    .tooltip(tip.as_ref())
                    .selected(e.floors_open)
                    .show(ui)
                    .clicked()
                {
                    e.floors_open = !e.floors_open;
                }
            }
            separator(ui, &t);

            // the view
            let plan = i18n.t("editor-view-plan");
            let v3d = i18n.t("editor-view-3d-short");
            let wall = i18n.t("editor-view-wall");
            let mut choice = match (e.wall_view.is_some(), e.view) {
                (true, _) => ViewChoice::Wall,
                (false, EditorView::Plan) => ViewChoice::Plan,
                (false, EditorView::Preview3d) => ViewChoice::Preview3d,
            };
            let mut opts = vec![
                (ViewChoice::Plan, plan.as_ref()),
                (ViewChoice::Preview3d, v3d.as_ref()),
            ];
            if full {
                opts.push((ViewChoice::Wall, wall.as_ref()));
            }
            if Segmented::new("editor-view", &mut choice, &opts)
                .show(ui)
                .changed()
            {
                e.choose_view(house, choice);
            }
            separator(ui, &t);

            // undo / redo
            let undo_tip = i18n.t("editor-undo");
            let redo_tip = i18n.t("editor-redo");
            let r = ui
                .add_enabled_ui(e.stack.can_undo(), |ui| {
                    IconButton::new(Icon::Undo2)
                        .tooltip(undo_tip.as_ref())
                        .show(ui)
                })
                .inner;
            state.undo_rect = Some(r.rect);
            out.undo = r.clicked();
            out.redo = ui
                .add_enabled_ui(e.stack.can_redo(), |ui| {
                    IconButton::new(Icon::Redo2)
                        .tooltip(redo_tip.as_ref())
                        .show(ui)
                })
                .inner
                .clicked();

            // the wall tool's thickness
            if full && e.tool == Tool::Wall {
                separator(ui, &t);
                let tip = i18n.t("editor-thickness");
                if !compact {
                    ui.label(text::small(tip.as_ref(), &t));
                }
                // 5 mm wall-thickness input: exempt from the 2-decimal display rule (review N9)
                let fmt = |v: f32| format!("{v:.3} m");
                Stepper::new(&mut e.wall.thickness, 0.005, 0.05..=1.0, &fmt)
                    .show(ui)
                    .on_hover_text(tip.as_ref());
            }

            // right side: the dialogs, the dirty mark and Save
            let left_end = ui.min_rect().max.x;
            let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let save = i18n.t("editor-save");
                let kind = if e.dirty {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                out.save = Button::new(save.as_ref())
                    .icon(Icon::Save)
                    .kind(kind)
                    .size(ButtonSize::S)
                    .show(ui)
                    .on_hover_text(i18n.t("editor-save-hint"))
                    .clicked();
                if e.dirty {
                    Pill::new(i18n.t("editor-unsaved-pill").as_ref(), t.warn).show(ui);
                }
                if !full {
                    return;
                }
                separator(ui, &t);
                if compact {
                    let tip = i18n.t("editor-more");
                    let r = IconButton::new(Icon::Ellipsis)
                        .tooltip(tip.as_ref())
                        .selected(state.more_open)
                        .show(ui);
                    state.more_rect = Some(r.rect);
                    if r.clicked() {
                        state.more_open = !state.more_open;
                    }
                } else {
                    state.more_rect = None;
                    // right to left: the first action ends up rightmost
                    for (act, icon, label, sel) in actions.iter().rev() {
                        let r = IconButton::new(*icon)
                            .tooltip(label.as_ref())
                            .selected(*sel)
                            .show(ui);
                        if r.clicked() {
                            picked = Some(*act);
                        }
                    }
                }
            });
            state.bar_groups = Some((left_end, right.response.rect.min.x));
        });
    if !(full && compact) {
        state.more_open = false;
    }
    if let Some(anchor) = state.more_rect.filter(|_| full && compact) {
        let mut close = false;
        Popover::new("editor-more", anchor).width(220.0).show(
            root.ctx(),
            &mut state.more_open,
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (act, icon, label, _) in &actions {
                    if Button::new(label.as_ref())
                        .icon(*icon)
                        .kind(ButtonKind::Ghost)
                        .size(ButtonSize::S)
                        .show(ui)
                        .clicked()
                    {
                        picked = Some(*act);
                        close = true;
                    }
                }
            },
        );
        if close {
            state.more_open = false;
        }
    }
    match picked {
        Some(BarAction::Triggers) => e.triggers_open = !e.triggers_open,
        Some(BarAction::Floors) => e.floors_open = !e.floors_open,
        Some(BarAction::List) => out.list = true,
        Some(BarAction::Dashboards) => out.dashboards = true,
        Some(BarAction::Import) => out.import = true,
        Some(BarAction::TouchPin) => out.touch_pin = true,
        Some(BarAction::SaveView) => out.save_view = true,
        None => {}
    }
    out
}

/// The context bar's dialogs (icons on Desktop, the "more" popover below).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarAction {
    Floors,
    Triggers,
    List,
    Dashboards,
    Import,
    TouchPin,
    SaveView,
}

/// A vertical hairline between groups of the context bar.
fn separator(ui: &mut Ui, t: &crate::ds::Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 20.0), egui::Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), egui::Stroke::new(1.0, t.line2));
}

/// The tool rail: a glass column at the stage's left edge (full scope only).
pub fn tool_rail(
    ctx: &egui::Context,
    state: &mut EditorChromeState,
    i18n: &I18n,
    e: &mut Editor,
    stage: Rect,
) {
    state.tool_rects.clear();
    if e.scope != EditorScope::Full {
        return;
    }
    let tips = [
        (
            Tool::Select,
            Icon::MousePointer2,
            i18n.t("editor-tool-select"),
        ),
        (Tool::Wall, Icon::BrickWall, i18n.t("editor-tool-wall")),
        (Tool::Door, Icon::DoorOpen, i18n.t("editor-tool-door")),
        (Tool::Window, Icon::AppWindow, i18n.t("editor-tool-window")),
        (Tool::Object, Icon::Box, i18n.t("editor-tool-object")),
        (Tool::Area, Icon::Trees, i18n.t("editor-tool-area")),
        (Tool::Void, Icon::SquareDashed, i18n.t("editor-tool-void")),
    ];
    egui::Area::new(egui::Id::unique("editor-tool-rail"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(stage.min.x + 16.0, stage.min.y + 16.0))
        .fade_in(false)
        .show(ctx, |ui| {
            let t = crate::ds::tokens(ui.ctx());
            let side = t.touch(36.0);
            let n = tips.len() as f32;
            let rect = Rect::from_min_size(
                ui.max_rect().min,
                vec2(side + 12.0, n * side + (n - 1.0) * 4.0 + 12.0),
            );
            paint_glass(ui, rect, t.radius.panel, true);
            let mut col = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(6.0))
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            col.spacing_mut().item_spacing.y = 4.0;
            for (tool, icon, tip) in &tips {
                let r = IconButton::new(*icon)
                    .size(36.0)
                    .tooltip(tip.as_ref())
                    .selected(e.tool == *tool)
                    .show(&mut col);
                state.tool_rects.push((*tool, r.rect));
                // "Add object" again shows the whole library (F8)
                if r.clicked() && (e.tool != *tool || *tool == Tool::Object) {
                    e.set_tool(*tool);
                }
            }
            ui.allocate_rect(rect, egui::Sense::hover());
        });
}

impl Editor {
    /// Switches the tool; a wall chain in progress is dropped.
    pub fn set_tool(&mut self, tool: Tool) {
        if tool != Tool::Wall {
            self.wall.points.clear();
            self.wall.typed.clear();
        }
        if tool != Tool::Area {
            self.area.cancel();
        }
        if tool == Tool::Object {
            // "Add object" shows the whole library, not the last object's form (F8)
            self.selection = None;
            self.object_form = None;
            self.opening_form = None;
            self.room_form = None;
            self.library_query.clear();
        }
        self.tool = tool;
    }
}

/// The inspector (a glass panel docked right): the selection's properties, the object
/// library with the object tool, or a hint. Changes go to `e.pending`.
#[allow(clippy::too_many_arguments)]
pub fn inspector(
    root: &mut Ui,
    state: &mut EditorChromeState,
    i18n: &I18n,
    e: &mut Editor,
    house: &House,
    dashboards: Option<&floorlight_protocol::dash::Dashboards>,
    bp: Breakpoint,
) {
    let t = crate::ds::tokens(root.ctx());
    let w = if bp == Breakpoint::Desktop {
        INSPECTOR_W
    } else {
        INSPECTOR_W - 40.0
    };
    egui::Panel::right("editor-inspector")
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .exact_size(w + GAP)
        .show(root, |ui| {
            let col = ui.max_rect();
            let rect = Rect::from_min_max(
                pos2(col.min.x, col.min.y + GAP),
                pos2(col.max.x - GAP, col.max.y - GAP),
            );
            state.inspector_rect = Some(rect);
            paint_glass(ui, rect, t.radius.panel, true);
            // the glass takes the pointer: no plan pan through the panel
            ui.interact(
                rect,
                egui::Id::unique("editor-inspector-body"),
                egui::Sense::click(),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink2(vec2(16.0, 14.0)))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing.y = t.space[2];
                    inspector_body(ui, i18n, e, house, dashboards, &t);
                });
        });
}

fn inspector_body(
    ui: &mut Ui,
    i18n: &I18n,
    e: &mut Editor,
    house: &House,
    dashboards: Option<&floorlight_protocol::dash::Dashboards>,
    t: &crate::ds::Tokens,
) {
    if let Some(msg) = &e.message {
        // editor messages are Fluent keys or error texts (P6.4.1)
        ui.label(text::small(i18n.message(msg), t).color(t.alert));
    }
    let anything = e.room_form.is_some() || e.selection.is_some() || e.tool == Tool::Object;
    // F11: the inspector shows one thing — a selected object/opening/wall/node wins over a
    // room form; the room form only appears when nothing else is selected.
    if e.selection.is_some() {
        e.show_object_form(ui, i18n, house, dashboards);
        e.show_opening_form(ui, i18n, house);
        if matches!(e.selection, Some(Hit::Wall(_))) {
            wall_fields(ui, i18n, e, house, t);
        }
        if let Some(Hit::Node(n)) = &e.selection
            && let Some(&(x, y)) = house.floors.get(e.floor).and_then(|f| f.nodes.get(n))
        {
            ui.label(text::eyebrow(i18n.t("editor-node").as_ref(), t));
            let xs = format!("{x:.2} m");
            let ys = format!("{y:.2} m");
            let lx = i18n.t("editor-x");
            let ly = i18n.t("editor-y");
            crate::ds::surfaces::KeyValueGrid::new(&[
                (lx.as_ref(), xs.as_str(), true),
                (ly.as_ref(), ys.as_str(), true),
            ])
            .columns(2)
            .show(ui);
        }
    } else {
        e.show_room_form(ui, i18n, house);
    }
    e.show_library(ui, i18n);
    if !anything {
        empty_state(ui, i18n, e, house, t);
    }
}

/// The inspector without a selection: the floor's numbers and a hint.
fn empty_state(ui: &mut Ui, i18n: &I18n, e: &mut Editor, house: &House, t: &crate::ds::Tokens) {
    let Some(f) = house.floors.get(e.floor) else {
        return;
    };
    ui.label(text::eyebrow(i18n.t("editor-inspector").as_ref(), t));
    ui.label(text::title(f.name.as_str(), t));
    let walls = f.walls.len().to_string();
    // outdoor areas are counted apart (P9.3, ADR 0051)
    let outdoor = f.rooms.iter().filter(|r| r.outdoor).count();
    let rooms = (f.rooms.len() - outdoor).to_string();
    let areas = outdoor.to_string();
    let objects = f.objects.len().to_string();
    let lw = i18n.t("editor-count-walls");
    let lr = i18n.t("editor-count-rooms");
    let la = i18n.t("editor-count-outdoor");
    let lo = i18n.t("editor-count-objects");
    let cells = [
        (lw.as_ref(), walls.as_str(), true),
        (lr.as_ref(), rooms.as_str(), true),
        (lo.as_ref(), objects.as_str(), true),
        (la.as_ref(), areas.as_str(), true),
    ];
    let shown = if outdoor > 0 { 4 } else { 3 };
    crate::ds::surfaces::KeyValueGrid::new(&cells[..shown])
        .columns(if outdoor > 0 { 2 } else { 3 })
        .show(ui);
    ui.add_space(t.space[1]);
    let hint = if e.scope == EditorScope::Full {
        i18n.t("editor-inspector-hint")
    } else {
        i18n.t("editor-inspector-hint-touch")
    };
    ui.label(text::small(hint.as_ref(), t));
    plan_check(ui, i18n, e, f, t);
}

/// The plan check (ADR 0063): the validator's findings for this floor, each with a button
/// that selects the wall (or room) it is about. Computed once per edit of the floor.
fn plan_check(
    ui: &mut Ui,
    i18n: &I18n,
    e: &mut Editor,
    f: &floorlight_house::Floor,
    t: &crate::ds::Tokens,
) {
    use floorlight_house::validate::FindingKind;
    ui.add_space(t.space[2]);
    crate::ds::surfaces::Section::separator(ui);
    ui.label(text::title(i18n.t("check-title").as_ref(), t));
    let findings = e.plan_findings(f);
    if findings.is_empty() {
        ui.horizontal(|ui| {
            crate::ds::surfaces::StatusDot::new(t.ok).size(8.0).show(ui);
            ui.label(text::small(i18n.t("check-ok").as_ref(), t));
        });
        return;
    }
    let mut pick = None;
    for (i, fd) in findings.iter().enumerate() {
        let (key, color) = match fd.kind {
            FindingKind::CrossingWalls => ("check-crossing", t.alert),
            FindingKind::NodeOnWall => ("check-node-on-wall", t.warn),
            FindingKind::OverlappingRooms => ("check-overlap", t.warn),
            FindingKind::CollinearMerge => ("check-merge", t.info),
            FindingKind::ZeroLengthWall => ("check-zero", t.alert),
            FindingKind::DuplicateWall => ("check-duplicate", t.alert),
            FindingKind::UnknownNode => ("check-unknown-node", t.alert),
            FindingKind::CoincidentNodes => ("check-coincident", t.warn),
            FindingKind::OverlappingWalls => ("check-overlap-walls", t.alert),
        };
        ui.push_id(("plan-check", i), |ui| {
            ui.horizontal(|ui| {
                crate::ds::surfaces::StatusDot::new(color)
                    .size(8.0)
                    .show(ui);
                let label = i18n.t(key);
                let w = (ui.available_width() - 72.0).max(80.0);
                ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                    ui.set_width(w);
                    ui.add(egui::Label::new(text::small(label.as_ref(), t).color(t.text)).wrap());
                });
                if !fd.walls.is_empty()
                    && crate::ds::widgets::Button::new(&i18n.t("check-show"))
                        .kind(crate::ds::widgets::ButtonKind::Ghost)
                        .size(crate::ds::widgets::ButtonSize::S)
                        .show(ui)
                        .clicked()
                {
                    pick = fd.walls.first().cloned();
                }
            });
        });
    }
    if let Some(w) = pick {
        e.selection = Some(Hit::Wall(w));
    }
}

/// The selected wall's length, thickness and height, and the way to its wall view.
fn wall_fields(ui: &mut Ui, i18n: &I18n, e: &mut Editor, house: &House, t: &crate::ds::Tokens) {
    let Some(Hit::Wall(id)) = e.selection.clone() else {
        return;
    };
    let Some(f) = house.floors.get(e.floor) else {
        return;
    };
    let Some(w) = f.walls.iter().find(|w| w.id == id) else {
        e.selection = None;
        return;
    };
    let len = match (f.nodes.get(&w.from), f.nodes.get(&w.to)) {
        (Some(&a), Some(&b)) => glam::Vec2::from(a).distance(glam::Vec2::from(b)),
        _ => 0.0,
    };
    ui.label(text::eyebrow(i18n.t("editor-wall").as_ref(), t));
    ui.label(
        egui::RichText::new(id.as_str())
            .font(font(Weight::Mono, t.size.small))
            .color(t.faint),
    );
    let row = |ui: &mut Ui, key: &str, add: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal(|ui| {
            ui.set_min_height(t.touch(30.0));
            ui.label(text::body(i18n.t(key).as_ref(), t).color(t.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
        });
    };
    let mut thickness = w.thickness;
    let mut height = w.height.unwrap_or(f.height);
    let (mut set_thickness, mut set_height) = (false, false);
    row(ui, "editor-length", &mut |ui| {
        ui.label(
            egui::RichText::new(format!("{len:.2} m"))
                .font(font(Weight::Mono, t.size.body))
                .color(t.text),
        );
    });
    // 5 mm wall-thickness input: exempt from the 2-decimal display rule (review N9)
    let fmt3 = |v: f32| format!("{v:.3} m");
    let fmt2 = |v: f32| format!("{v:.2} m");
    row(ui, "editor-thickness", &mut |ui| {
        set_thickness = Stepper::new(&mut thickness, 0.005, 0.05..=1.0, &fmt3)
            .show(ui)
            .changed();
    });
    row(ui, "editor-height", &mut |ui| {
        set_height = Stepper::new(&mut height, 0.05, 0.5..=10.0, &fmt2)
            .show(ui)
            .changed();
    });
    if set_thickness || set_height {
        e.pending.push(EditCommand::SetWall {
            floor: f.id.clone(),
            wall: id.clone(),
            thickness: set_thickness.then_some(thickness),
            height: set_height.then_some(Some(height)),
        });
    }
    if Button::new(i18n.t("elevation-open").as_ref())
        .icon(Icon::PanelsTopLeft)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::S)
        .show(ui)
        .clicked()
    {
        e.open_wall_view(house, id);
    }
}

/// The keys hint at the stage's bottom left (Desktop only).
pub fn keys_hint(ctx: &egui::Context, i18n: &I18n, stage: Rect) {
    if Breakpoint::of(ctx.content_rect().size()) != Breakpoint::Desktop {
        return;
    }
    let t = crate::ds::tokens(ctx);
    egui::Area::new(egui::Id::unique("editor-keys"))
        .order(egui::Order::Middle)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(stage.min.x + 20.0, stage.max.y - 16.0))
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(i18n.t("editor-keys").as_ref())
                    .font(font(Weight::Mono, t.size.eyebrow - 1.0))
                    .color(t.faint),
            );
        });
}
