//! 3D view chrome (P8.3.2, design spec §5.2, §11.2): title block, glass tool column with
//! the walls, heatmap and layers popovers, the floor stack at the bottom right (P8.9.4)
//! and mono status text.

use egui::{Align2, Rect, pos2, vec2};
use floorlight_core::Replica;
use floorlight_house::{House, ObjectKind};
use floorlight_protocol::{ConnectionState, SunState};
use floorlight_render::Quality;
use floorlight_render::heat::HeatValue;
use floorlight_render::views::WallMode;

use crate::I18n;
use crate::app::host::DevicePrefs;
use crate::ds::icon::Icon;
use crate::ds::layout::Breakpoint;
use crate::ds::surfaces::{Popover, PopoverPlace};
use crate::ds::text::{self, Weight, font};
use crate::ds::widgets::{Button, ButtonKind, ButtonSize, IconButton, Segmented, Switch};
use crate::floor_stack::{FloorStack, FloorStackState, StackFloor};
use crate::overlay::MarkerDensity;

/// The buttons in the 3D view's top-right glass tool column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneTool {
    ZoomIn,
    ZoomOut,
    North,
    Home,
    Walls,
    Heatmap,
    Layers,
}

/// Which tool popover is open (at most one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolPopover {
    #[default]
    None,
    Walls,
    Heatmap,
    Layers,
}

/// Camera action requested by the 3D tool column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraAction {
    ZoomIn,
    ZoomOut,
    North,
    Home,
}

/// Persistent state of the 3D chrome (the open popover + last-frame rects for tests).
#[derive(Default)]
pub struct SceneChromeState {
    pub popover: ToolPopover,
    tool_rects: Vec<(SceneTool, Rect)>,
    pub floor_stack: FloorStackState,
    /// The heatmap mini scale's room dots (P8.9.5) and the one under the pointer.
    pub heat_dots: Vec<((usize, usize), Rect)>,
    pub heat_hover: Option<(usize, usize)>,
    pub title_rect: Option<Rect>,
    pub status_rect: Option<Rect>,
}

impl SceneChromeState {
    /// Whether the layers popover is open.
    pub fn layers_open(&self) -> bool {
        self.popover == ToolPopover::Layers
    }

    /// The floor stack's rect from the last pass (`None` with one floor).
    /// The whole tool group (popovers leave it free for one-tap switching).
    pub fn tools_rect(&self) -> Rect {
        self.tool_rects
            .iter()
            .fold(Rect::NOTHING, |acc, (_, r)| acc.union(*r))
    }

    pub fn floor_stack_rect(&self) -> Option<Rect> {
        self.floor_stack.rect
    }

    /// Screen rect of one tool-column button from the last UI pass (popover & tests).
    pub fn tool_rect(&self, tool: SceneTool) -> Option<Rect> {
        self.tool_rects
            .iter()
            .find(|(t, _)| *t == tool)
            .map(|(_, r)| *r)
    }
}

/// Read-only inputs for drawing the 3D view chrome.
pub struct SceneChromeCtx<'a> {
    pub free: Rect,
    /// The whole stage (right of the rail, below the header): the title block stays at its
    /// top left even while the docked panel narrows `free` (P8.4.1).
    pub stage: Rect,
    pub house: &'a House,
    /// Floors and rooms this device hides (P10.6.3).
    pub hidden: &'a crate::hidden::Hidden,
    pub replica: &'a Replica,
    pub i18n: &'a I18n,
    pub active_floor: Option<usize>,
    pub connection: ConnectionState,
    pub sun: Option<SunState>,
    pub allow_import: bool,
    /// `(visible alerts, of which warnings, worst colour)` for the title line (P8.5.2).
    pub alerts: (usize, usize, Option<egui::Color32>),
    /// The heatmap's mini scale under the status line, while the heatmap is on (U27).
    pub heat: Option<crate::heat::MiniScale<'a>>,
    /// Kiosk mode: no Ultra in the quality choice (ADR 0045).
    pub kiosk: bool,
    /// Whether the media pill is shown (owner E7: hidden by default, toggled here).
    pub media_show: bool,
    /// The extra heatmap sources this house offers (power, sensor kinds; ADR 0067).
    pub heat_extra: &'a [crate::features::heat_sources::SourceEntry],
}

/// Outputs produced by user interactions with the 3D chrome this frame.
#[derive(Default)]
pub struct SceneChromeOut {
    pub camera: Option<CameraAction>,
    pub floor: Option<Option<usize>>,
    pub view: Option<usize>,
    pub import: bool,
    /// The media pill was switched on or off in the layers menu.
    pub media_show: Option<bool>,
    /// The heatmap menu picked an extra source (`Some(None)`: back to a built-in one). The
    /// pick is already in [`DevicePrefs::heat_extra`]; this only says it changed.
    pub heat_extra: Option<Option<crate::features::heat_sources::HeatSource>>,
}

/// Short label for a floor in the floor stack ("EG", "OG", or short name).
pub fn short_floor_label(f: &floorlight_house::Floor) -> String {
    let id = f.id.as_str().trim();
    if !id.is_empty() && id.len() <= 4 {
        id.to_uppercase()
    } else if f.name.chars().count() <= 8 {
        f.name.clone()
    } else {
        id.to_uppercase()
    }
}

/// Counts (lit lamps, total bound lamps) on the currently visible floors.
fn lamp_counts(house: &House, replica: &Replica, active_floor: Option<usize>) -> (usize, usize) {
    let mut on = 0usize;
    let mut total = 0usize;
    for (fi, f) in house.floors.iter().enumerate() {
        if active_floor.is_some_and(|a| a != fi) {
            continue;
        }
        for o in &f.objects {
            if !matches!(o.kind, ObjectKind::Lamp(_)) {
                continue;
            }
            let Some(ent) = &o.entity else { continue };
            total += 1;
            if replica
                .view(&ent.to_ref())
                .is_some_and(|s| s.state.eq_ignore_ascii_case("on"))
            {
                on += 1;
            }
        }
    }
    (on, total)
}

/// Opens `want`, or closes it when it is open already.
fn toggle(open: &mut ToolPopover, want: ToolPopover) {
    *open = if *open == want {
        ToolPopover::None
    } else {
        want
    };
}

/// The rooms and the outdoor areas (P9.3, ADR 0051) of the active floor, or of every
/// floor without one: `(indoor, outdoor)`.
pub fn room_counts(house: &floorlight_house::House, active_floor: Option<usize>) -> (usize, usize) {
    let floors: &[floorlight_house::Floor] = match active_floor.and_then(|i| house.floors.get(i)) {
        Some(f) => std::slice::from_ref(f),
        None => &house.floors,
    };
    let rooms = floors.iter().flat_map(|f| &f.rooms);
    let outdoor = rooms.clone().filter(|r| r.outdoor).count();
    (rooms.count() - outdoor, outdoor)
}

/// Whether the title block shows the house name as display text. Short screens (a kiosk
/// at 800×480) leave it out: the name is in the header's breadcrumb, and the big text sat
/// over the model (preview 6).
pub fn shows_display_title(screen: egui::Vec2) -> bool {
    screen.y >= 600.0
}

/// Draws the complete 3D view chrome inside `ctx.free` (title block, tool column, its
/// popovers, the floor stack and status text).
pub fn show(
    egui_ctx: &egui::Context,
    state: &mut SceneChromeState,
    ctx: SceneChromeCtx<'_>,
    wall_mode: &mut WallMode,
    exploded: &mut bool,
    prefs: &mut DevicePrefs,
) -> SceneChromeOut {
    let mut out = SceneChromeOut::default();
    let t = crate::ds::tokens(egui_ctx);
    let bp = Breakpoint::of(egui_ctx.content_rect().size());
    let free = ctx.free;
    let i18n = ctx.i18n;

    // 1. Title block (top left, non-interactive)
    let floor_name = match ctx.active_floor.and_then(|i| ctx.house.floors.get(i)) {
        Some(f) => f.name.clone(),
        None if ctx.house.floors.len() == 1 => ctx.house.floors[0].name.clone(),
        None => i18n.t("chrome-all-floors").into_owned(),
    };
    let (room_count, outdoor_count) = room_counts(ctx.house, ctx.active_floor);
    let mut r_args = crate::FluentArgs::new();
    r_args.set("count", room_count);
    let mut eyebrow = format!(
        "{floor_name} · {}",
        i18n.t_args("chrome-rooms-count", Some(&r_args))
    );
    // outdoor areas are counted apart (P9.3, ADR 0051)
    if outdoor_count > 0 {
        let mut o_args = crate::FluentArgs::new();
        o_args.set("count", outdoor_count);
        eyebrow.push_str(" · ");
        eyebrow.push_str(&i18n.t_args("chrome-outdoor-count", Some(&o_args)));
    }
    let (lamps_on, lamps_total) = lamp_counts(ctx.house, ctx.replica, ctx.active_floor);
    let (pad_x, pad_y) = if bp == Breakpoint::Desktop {
        (24.0, 20.0)
    } else {
        (16.0, 12.0)
    };
    let title_pos = pos2(ctx.stage.min.x + pad_x, ctx.stage.min.y + pad_y);
    // the title block never runs under the tool column (design system v2: phone layout)
    let tool_side = t.touch(t.control.m) + 8.0;
    let title_w = (free.max.x - 16.0 - tool_side - t.space[3] - title_pos.x).max(120.0);
    let title_resp = egui::Area::new(egui::Id::unique("scene-title"))
        .order(egui::Order::Middle)
        .fixed_pos(title_pos)
        .interactable(false)
        .fade_in(false)
        .show(egui_ctx, |ui| {
            // plain text, not a selectable target (touch, P8.8.2)
            ui.style_mut().interaction.selectable_labels = false;
            ui.set_max_width(title_w);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(egui::Label::new(text::eyebrow(&eyebrow, &t)).wrap());
            let name = if ctx.house.name.trim().is_empty() {
                "floorlight"
            } else {
                ctx.house.name.as_str()
            };
            // the phone names the house in its header already
            if bp != Breakpoint::Phone && shows_display_title(egui_ctx.content_rect().size()) {
                ui.add(egui::Label::new(text::display(name, &t, true)).truncate());
                ui.add_space(t.space[0] * 0.5);
            }
            // each item stays whole: a narrow screen moves it to the next line instead of
            // breaking "5 notices, 4 warnings" in the middle (owner test 1.3.0-rc.1)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let live = ctx.connection == ConnectionState::Connected;
                let dot_col = if live { t.text } else { t.warn };
                let (dr, _) = ui.allocate_exact_size(vec2(6.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dr.center(), 2.75, dot_col);
                let live_lbl = i18n.t(if live {
                    "chrome-live"
                } else {
                    "chrome-offline"
                });
                ui.add(egui::Label::new(text::small(live_lbl.as_ref(), &t)).extend());
                if lamps_total > 0 {
                    ui.add_space(t.space[0] * 1.5);
                    let mut l_args = crate::FluentArgs::new();
                    l_args.set("on", lamps_on);
                    l_args.set("total", lamps_total);
                    let l_txt = i18n.t_args("chrome-lamps-on", Some(&l_args));
                    ui.add(egui::Label::new(text::small(l_txt.as_ref(), &t)).extend());
                }
                // "● 2 notices, 1 warning" (P8.5.2)
                let (all, warn, color) = ctx.alerts;
                if all > 0 {
                    ui.add_space(t.space[0] * 1.5);
                    let (dr, _) = ui.allocate_exact_size(vec2(6.0, 14.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dr.center(), 2.75, color.unwrap_or(t.warn));
                    let mut a_args = crate::FluentArgs::new();
                    a_args.set("all", all as i64);
                    a_args.set("warn", warn as i64);
                    let a_txt = i18n.t_args("chrome-alerts", Some(&a_args));
                    ui.add(egui::Label::new(text::small(a_txt.as_ref(), &t)).extend());
                }
            });
        });
    let old_title = state.title_rect;
    state.title_rect = Some(title_resp.response.rect);

    // 1b. The heatmap's mini scale under the title block (U27, D32); its own area, so the
    // title stays non-interactive while the dots take the hover
    state.heat_dots.clear();
    state.heat_hover = None;
    if let Some(scale) = &ctx.heat {
        let resp = egui::Area::new(egui::Id::unique("heat-scale"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(title_pos.x, title_resp.response.rect.max.y + 8.0))
            .fade_in(false)
            .show(egui_ctx, |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                crate::heat::mini_scale(
                    ui,
                    i18n,
                    scale,
                    &mut state.heat_dots,
                    &mut state.heat_hover,
                );
            });
        // the docked panel and the info card start below the whole title block
        state.title_rect = state.title_rect.map(|r| r.union(resp.response.rect));
    }
    // the docked panel reads the title block's bottom from the last pass: when it moved
    // (the scale came or went), one more pass places the panel (no idle loop: it settles)
    if state.title_rect != old_title {
        egui_ctx.request_repaint();
    }

    // 2. Tool column (top right, 6 glass icon buttons)
    state.tool_rects.clear();
    let tools_pos = pos2(free.max.x - 16.0, free.min.y + pad_y);
    let tip_in = i18n.t("chrome-tool-zoom-in");
    let tip_out = i18n.t("chrome-tool-zoom-out");
    let tip_north = i18n.t("chrome-tool-north");
    let tip_home = i18n.t("chrome-tool-home");
    let tip_walls = i18n.t("chrome-tool-walls");
    let tip_heat = i18n.t("heat-title");
    let tip_layers = i18n.t("chrome-tool-layers");
    // the floor stack sits at the bottom right; the column becomes a row when both do not
    // fit above each other (a sheet on the kiosk)
    let stack_h = state.floor_stack.rect.map_or(0.0, |r| r.height() + 16.0);
    egui::Area::new(egui::Id::unique("scene-tools"))
        .order(egui::Order::Middle)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(tools_pos)
        .fade_in(false)
        .show(egui_ctx, |ui| {
            // one joined group of plain buttons on a floating panel (design system v2)
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            let group_bg = ui.painter().add(egui::Shape::Noop);
            // a row when the stage is too short for the column (a sheet on the kiosk)
            let side = crate::ds::tokens(ui.ctx()).touch(t.control.m);
            // 1.1.1: a phone zooms and turns with two fingers; the column keeps the rest
            let phone = bp == Breakpoint::Phone;
            let n_tools = if phone { 4.0 } else { 7.0 };
            let column_h = n_tools * side + (n_tools - 1.0) * 2.0;
            let as_row = free.height() - 2.0 * pad_y < column_h + stack_h;
            let specs = [
                (SceneTool::ZoomIn, Icon::Plus, tip_in.as_ref(), false),
                (SceneTool::ZoomOut, Icon::Minus, tip_out.as_ref(), false),
                (SceneTool::North, Icon::Compass, tip_north.as_ref(), false),
                (SceneTool::Home, Icon::RotateCcw, tip_home.as_ref(), false),
                (
                    SceneTool::Walls,
                    Icon::BrickWall,
                    tip_walls.as_ref(),
                    state.popover == ToolPopover::Walls || *wall_mode != WallMode::Auto,
                ),
                (
                    SceneTool::Heatmap,
                    Icon::Thermometer,
                    tip_heat.as_ref(),
                    state.popover == ToolPopover::Heatmap || prefs.heatmap.is_some(),
                ),
                (
                    SceneTool::Layers,
                    Icon::Layers,
                    tip_layers.as_ref(),
                    state.popover == ToolPopover::Layers,
                ),
            ];
            let mut buttons = |ui: &mut egui::Ui| {
                for (tool, icon, tip, sel) in specs {
                    if phone
                        && matches!(
                            tool,
                            SceneTool::ZoomIn | SceneTool::ZoomOut | SceneTool::North
                        )
                    {
                        continue;
                    }
                    let r = IconButton::new(icon)
                        .size(t.control.m)
                        .tooltip(tip)
                        .selected(sel)
                        .show(ui);
                    state.tool_rects.push((tool, r.rect));
                    if r.clicked() {
                        match tool {
                            SceneTool::ZoomIn => out.camera = Some(CameraAction::ZoomIn),
                            SceneTool::ZoomOut => out.camera = Some(CameraAction::ZoomOut),
                            SceneTool::North => out.camera = Some(CameraAction::North),
                            SceneTool::Home => out.camera = Some(CameraAction::Home),
                            SceneTool::Walls => toggle(&mut state.popover, ToolPopover::Walls),
                            SceneTool::Heatmap => toggle(&mut state.popover, ToolPopover::Heatmap),
                            SceneTool::Layers => toggle(&mut state.popover, ToolPopover::Layers),
                        }
                    }
                }
            };
            let group = egui::Frame::new()
                .inner_margin(4.0)
                .show(ui, |ui| {
                    if as_row {
                        ui.horizontal(|ui| buttons(ui));
                    } else {
                        ui.vertical(|ui| buttons(ui));
                    }
                })
                .response
                .rect;
            let bg = vec![
                egui::Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: t.shade,
                }
                .as_shape(group, t.radius.panel)
                .into(),
                egui::Shape::rect_filled(group, t.radius.panel, t.panel),
                egui::Shape::rect_stroke(
                    group,
                    t.radius.panel,
                    egui::Stroke::new(1.0, t.line2),
                    egui::StrokeKind::Inside,
                ),
            ];
            ui.painter().set(group_bg, egui::Shape::Vec(bg));
        });

    // 3. Walls and heatmap popovers (left of their buttons)
    let walls_head = i18n.t("chrome-walls-head");
    let w_auto = i18n.t("chrome-walls-auto");
    let w_high = i18n.t("walls-high");
    let w_low = i18n.t("walls-low");
    if state.popover == ToolPopover::Walls
        && let Some(anchor) = state.tool_rect(SceneTool::Walls)
    {
        let mut open = true;
        Popover::new("scene-walls", anchor)
            .width(240.0)
            .hole(state.tools_rect())
            .place(PopoverPlace::LeftTop)
            .show(egui_ctx, &mut open, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(text::eyebrow(walls_head.as_ref(), &t));
                let opts = [
                    (WallMode::Auto, w_auto.as_ref()),
                    (WallMode::AllHigh, w_high.as_ref()),
                    (WallMode::AllLow, w_low.as_ref()),
                ];
                Segmented::new("walls-mode", wall_mode, &opts).show(ui);
            });
        if !open {
            state.popover = ToolPopover::None;
        }
    }
    let heat_head = i18n.t("heat-title");
    let h_off = i18n.t("heat-off");
    let h_temp = i18n.t("heat-temperature");
    let h_hum = i18n.t("heat-humidity");
    let h_co2 = i18n.t("heat-co2");
    if state.popover == ToolPopover::Heatmap
        && let Some(anchor) = state.tool_rect(SceneTool::Heatmap)
    {
        let mut open = true;
        Popover::new("scene-heat", anchor)
            .width(320.0)
            .hole(state.tools_rect())
            .place(PopoverPlace::LeftTop)
            .show(egui_ctx, &mut open, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(text::eyebrow(heat_head.as_ref(), &t));
                let opts = [
                    (None, h_off.as_ref()),
                    (Some(HeatValue::Temperature), h_temp.as_ref()),
                    (Some(HeatValue::Humidity), h_hum.as_ref()),
                    (Some(HeatValue::Co2), h_co2.as_ref()),
                ];
                let before = prefs.heatmap;
                Segmented::new("heat-value", &mut prefs.heatmap, &opts).show(ui);
                if prefs.heatmap != before {
                    prefs.heat_extra = None;
                    out.heat_extra = Some(None);
                }
                // more sources this house offers: power, signal strength, light, … (1.3)
                let extra: Vec<_> = ctx
                    .heat_extra
                    .iter()
                    .filter(|e| {
                        !matches!(
                            e.source,
                            crate::features::heat_sources::HeatSource::Builtin(_)
                        )
                    })
                    .collect();
                if !extra.is_empty() {
                    crate::ds::surfaces::Section::separator(ui);
                    ui.label(text::small(i18n.t("heat-more").as_ref(), &t));
                    for e in extra {
                        let label = match crate::features::heat_sources::label_key(&e.source) {
                            Some(k) => i18n.t(k).into_owned(),
                            None => match &e.source {
                                crate::features::heat_sources::HeatSource::Sensor(k) => {
                                    let mut a = crate::FluentArgs::new();
                                    a.set("kind", k.to_string());
                                    i18n.t_args("heat-sensor-other", Some(&a)).into_owned()
                                }
                                _ => String::new(),
                            },
                        };
                        let on = prefs.heat_extra.as_ref() == Some(&e.source);
                        let count = (e.rooms + e.points).to_string();
                        if crate::ds::widgets::MenuItem::new(&label)
                            .detail(&count)
                            .selected(on)
                            .show(ui)
                            .clicked()
                        {
                            prefs.heatmap = None;
                            prefs.heat_extra = (!on).then(|| e.source.clone());
                            out.heat_extra = Some(prefs.heat_extra.clone());
                        }
                    }
                }
            });
        if !open {
            state.popover = ToolPopover::None;
        }
    }

    // 4. Layers popover (anchored left of the Layers button)
    if state.popover == ToolPopover::Layers
        && let Some(anchor) = state.tool_rect(SceneTool::Layers)
    {
        let mut close_layers = false;
        let mut open = true;
        Popover::new("scene-layers", anchor)
            .width(276.0)
            .hole(state.tools_rect())
            .place(PopoverPlace::LeftTop)
            .show(egui_ctx, &mut open, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(text::eyebrow(tip_layers.as_ref(), &t));

                // Markers
                ui.label(text::small(i18n.t("markers-title").as_ref(), &t));
                let m_all = i18n.t("markers-all");
                let m_imp = i18n.t("markers-important");
                let m_none = i18n.t("markers-none");
                let m_opts = [
                    (MarkerDensity::All, m_all.as_ref()),
                    (MarkerDensity::Important, m_imp.as_ref()),
                    (MarkerDensity::None, m_none.as_ref()),
                ];
                Segmented::new("layers-markers", &mut prefs.marker_density, &m_opts).show(ui);

                // Roof toggle
                ui.horizontal(|ui| {
                    ui.label(text::body(i18n.t("view-roof").as_ref(), &t))
                        .on_hover_text(i18n.t("view-roof-hint"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Switch::new(&mut prefs.roof).show(ui);
                    });
                });

                // Media controls (owner E7: hideable, hidden by default)
                ui.horizontal(|ui| {
                    ui.label(text::body(i18n.t("view-media-bar").as_ref(), &t));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = ctx.media_show;
                        if Switch::new(&mut on).show(ui).changed() {
                            out.media_show = Some(on);
                        }
                    });
                });

                // Exploded view toggle (multi-floor houses)
                if ctx.house.floors.len() >= 2 {
                    ui.horizontal(|ui| {
                        ui.label(text::body(i18n.t("view-exploded").as_ref(), &t));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Switch::new(exploded).show(ui);
                        });
                    });
                }

                // Quality
                ui.label(text::small(i18n.t("settings-quality").as_ref(), &t));
                let choices = crate::panels::settings::quality_choices(
                    cfg!(target_arch = "wasm32"),
                    ctx.kiosk,
                );
                let q_labels: Vec<String> = choices
                    .iter()
                    .map(|q| {
                        i18n.t(&format!("settings-quality-{}", q.as_str()))
                            .into_owned()
                    })
                    .collect();
                let q_opts: Vec<(Quality, &str)> = choices
                    .iter()
                    .zip(&q_labels)
                    .map(|(q, l)| (*q, l.as_str()))
                    .collect();
                Segmented::new("layers-quality", &mut prefs.quality, &q_opts).show(ui);

                // Saved views
                if !ctx.house.views.is_empty() {
                    ui.separator();
                    ui.label(text::eyebrow(i18n.t("views-title").as_ref(), &t));
                    for (i, v) in ctx.house.views.iter().enumerate() {
                        let mut b = Button::new(&v.name)
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::S);
                        if v.home {
                            b = b.icon(Icon::House);
                        }
                        if b.show(ui).clicked() {
                            out.view = Some(i);
                            close_layers = true;
                        }
                    }
                }

                // Import house
                if ctx.allow_import {
                    ui.separator();
                    if Button::new(i18n.t("import-button").as_ref())
                        .icon(Icon::Upload)
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::S)
                        .show(ui)
                        .clicked()
                    {
                        out.import = true;
                        close_layers = true;
                    }
                }
            });
        if close_layers || !open {
            state.popover = ToolPopover::None;
        }
    }

    // 5. Floor stack (bottom right; hidden with one floor)
    let shorts: Vec<String> = ctx.house.floors.iter().map(short_floor_label).collect();
    let floors: Vec<StackFloor<'_>> = ctx
        .house
        .floors
        .iter()
        .zip(&shorts)
        .enumerate()
        .filter(|(i, _)| !ctx.hidden.floor(*i))
        .map(|(index, (f, short))| StackFloor {
            index,
            short,
            name: f.name.as_str(),
        })
        .collect();
    let all_lbl = i18n.t("floors-all");
    let stack = crate::floor_stack::show(
        egui_ctx,
        &mut state.floor_stack,
        FloorStack {
            floors: &floors,
            active: ctx.active_floor,
            exploded: *exploded,
            compact: bp != Breakpoint::Desktop,
            all_label: all_lbl.as_ref(),
            anchor: pos2(free.max.x - 16.0, free.max.y - 16.0),
        },
    );
    if stack.toggle_exploded {
        *exploded = !*exploded;
    } else if stack.pick.is_some() {
        out.floor = stack.pick;
    }

    // 6. Status text (bottom right above the floor stack, mono, faint; Desktop only)
    if bp == Breakpoint::Desktop {
        let status_y = state
            .floor_stack
            .rect
            .map_or(free.max.y - 16.0, |r| r.min.y - 12.0);
        let status_pos = pos2(free.max.x - 20.0, status_y);
        let hint = i18n.t("chrome-hint");
        let sun_line = ctx.sun.map(|s| {
            let mut a = crate::FluentArgs::new();
            a.set("az", s.azimuth_deg.round() as i32);
            a.set("alt", s.elevation_deg.round() as i32);
            i18n.t_args("chrome-sun-status", Some(&a)).into_owned()
        });
        let s_resp = egui::Area::new(egui::Id::unique("scene-status"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(status_pos)
            .interactable(false)
            .fade_in(false)
            .show(egui_ctx, |ui| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if let Some(line) = sun_line {
                        ui.label(
                            egui::RichText::new(line)
                                .font(font(Weight::Mono, t.size.eyebrow - 1.0))
                                .color(t.faint),
                        );
                    }
                    ui.label(
                        egui::RichText::new(hint.as_ref())
                            .font(font(Weight::Mono, t.size.eyebrow - 1.0))
                            .color(t.faint),
                    );
                });
            });
        state.status_rect = Some(s_resp.response.rect);
    } else {
        state.status_rect = None;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_screens_leave_out_the_display_title() {
        assert!(shows_display_title(egui::vec2(1440.0, 900.0)));
        assert!(shows_display_title(egui::vec2(820.0, 1180.0)));
        assert!(!shows_display_title(egui::vec2(800.0, 480.0)));
    }
}
