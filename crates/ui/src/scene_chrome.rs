//! 3D view chrome (P8.3.2, design spec §5.2): title block, glass tool column with the
//! layers popover, bottom segmented bar (floors, heatmap, walls) and mono status text.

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
use crate::ds::widgets::{
    Button, ButtonKind, ButtonSize, IconButton, Segmented, SegmentedBar, Switch,
};
use crate::overlay::MarkerDensity;

/// The six buttons in the 3D view's top-right glass tool column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneTool {
    ZoomIn,
    ZoomOut,
    North,
    Home,
    Walls,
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

/// Persistent state of the 3D chrome (layers popover open + last-frame rects for tests).
#[derive(Default)]
pub struct SceneChromeState {
    pub layers_open: bool,
    tool_rects: Vec<(SceneTool, Rect)>,
    pub bar_rect: Option<Rect>,
    pub title_rect: Option<Rect>,
    pub status_rect: Option<Rect>,
}

impl SceneChromeState {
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
    pub replica: &'a Replica,
    pub i18n: &'a I18n,
    pub active_floor: Option<usize>,
    pub connection: ConnectionState,
    pub sun: Option<SunState>,
    pub allow_import: bool,
    /// `(visible alerts, of which warnings, worst colour)` for the title line (P8.5.2).
    pub alerts: (usize, usize, Option<egui::Color32>),
}

/// Outputs produced by user interactions with the 3D chrome this frame.
#[derive(Default)]
pub struct SceneChromeOut {
    pub camera: Option<CameraAction>,
    pub floor: Option<Option<usize>>,
    pub view: Option<usize>,
    pub import: bool,
}

/// Short label for a floor in the bottom segmented bar ("EG", "OG", or short name).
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

/// Cycles wall cutaway mode: Auto → AllHigh → AllLow → Auto.
pub fn next_wall_mode(m: WallMode) -> WallMode {
    match m {
        WallMode::Auto => WallMode::AllHigh,
        WallMode::AllHigh => WallMode::AllLow,
        WallMode::AllLow => WallMode::Auto,
    }
}

/// Draws the complete 3D view chrome inside `ctx.free` (title block, tool column, layers
/// popover, bottom segmented bar and status text).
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
    let room_count: usize = match ctx.active_floor.and_then(|i| ctx.house.floors.get(i)) {
        Some(f) => f.rooms.len(),
        None => ctx.house.floors.iter().map(|f| f.rooms.len()).sum(),
    };
    let mut r_args = crate::FluentArgs::new();
    r_args.set("count", room_count);
    let eyebrow = format!(
        "{floor_name} · {}",
        i18n.t_args("chrome-rooms-count", Some(&r_args))
    );
    let (lamps_on, lamps_total) = lamp_counts(ctx.house, ctx.replica, ctx.active_floor);
    let (pad_x, pad_y) = if bp == Breakpoint::Desktop {
        (24.0, 20.0)
    } else {
        (16.0, 12.0)
    };
    let title_pos = pos2(ctx.stage.min.x + pad_x, ctx.stage.min.y + pad_y);
    let title_resp = egui::Area::new(egui::Id::unique("scene-title"))
        .order(egui::Order::Middle)
        .fixed_pos(title_pos)
        .interactable(false)
        .fade_in(false)
        .show(egui_ctx, |ui| {
            // plain text, not a selectable target (touch, P8.8.2)
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(text::eyebrow(&eyebrow, &t));
            let name = if ctx.house.name.trim().is_empty() {
                "floorlight"
            } else {
                ctx.house.name.as_str()
            };
            ui.label(text::display(name, &t, bp != Breakpoint::Desktop));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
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
                ui.label(text::small(live_lbl.as_ref(), &t));
                if lamps_total > 0 {
                    ui.add_space(6.0);
                    let mut l_args = crate::FluentArgs::new();
                    l_args.set("on", lamps_on);
                    l_args.set("total", lamps_total);
                    let l_txt = i18n.t_args("chrome-lamps-on", Some(&l_args));
                    ui.label(text::small(l_txt.as_ref(), &t));
                }
                // "● 2 notices, 1 warning" (P8.5.2)
                let (all, warn, color) = ctx.alerts;
                if all > 0 {
                    ui.add_space(6.0);
                    let (dr, _) = ui.allocate_exact_size(vec2(6.0, 14.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dr.center(), 2.75, color.unwrap_or(t.warn));
                    let mut a_args = crate::FluentArgs::new();
                    a_args.set("all", all as i64);
                    a_args.set("warn", warn as i64);
                    let a_txt = i18n.t_args("chrome-alerts", Some(&a_args));
                    ui.label(text::small(a_txt.as_ref(), &t));
                }
            });
        });
    state.title_rect = Some(title_resp.response.rect);

    // 2. Tool column (top right, 6 glass icon buttons)
    state.tool_rects.clear();
    let tools_pos = pos2(free.max.x - 16.0, free.min.y + pad_y);
    let tip_in = i18n.t("chrome-tool-zoom-in");
    let tip_out = i18n.t("chrome-tool-zoom-out");
    let tip_north = i18n.t("chrome-tool-north");
    let tip_home = i18n.t("chrome-tool-home");
    let tip_walls = i18n.t("chrome-tool-walls");
    let tip_layers = i18n.t("chrome-tool-layers");
    egui::Area::new(egui::Id::unique("scene-tools"))
        .order(egui::Order::Middle)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(tools_pos)
        .fade_in(false)
        .show(egui_ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            // a row when the stage is too short for the column (a sheet on the kiosk)
            let side = crate::ds::tokens(ui.ctx()).touch(36.0);
            let column_h = 6.0 * side + 5.0 * 8.0;
            let as_row = free.height() - 2.0 * pad_y < column_h;
            let specs = [
                (SceneTool::ZoomIn, Icon::Plus, tip_in.as_ref(), false),
                (SceneTool::ZoomOut, Icon::Minus, tip_out.as_ref(), false),
                (SceneTool::North, Icon::Compass, tip_north.as_ref(), false),
                (SceneTool::Home, Icon::RotateCcw, tip_home.as_ref(), false),
                (
                    SceneTool::Walls,
                    Icon::House,
                    tip_walls.as_ref(),
                    *wall_mode != WallMode::Auto,
                ),
                (
                    SceneTool::Layers,
                    Icon::Layers,
                    tip_layers.as_ref(),
                    state.layers_open,
                ),
            ];
            let mut buttons = |ui: &mut egui::Ui| {
                for (tool, icon, tip, sel) in specs {
                    let r = IconButton::new(icon)
                        .glass()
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
                            SceneTool::Walls => *wall_mode = next_wall_mode(*wall_mode),
                            SceneTool::Layers => state.layers_open = !state.layers_open,
                        }
                    }
                }
            };
            if as_row {
                ui.horizontal(|ui| buttons(ui));
            } else {
                buttons(ui);
            }
        });

    // 3. Layers popover (anchored left of the Layers button)
    if let Some(anchor) = state.tool_rect(SceneTool::Layers) {
        let mut close_layers = false;
        Popover::new("scene-layers", anchor)
            .width(276.0)
            .place(PopoverPlace::LeftTop)
            .show(egui_ctx, &mut state.layers_open, |ui| {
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
                let q_auto = i18n.t("settings-quality-auto");
                let q_high = i18n.t("settings-quality-high");
                let q_med = i18n.t("settings-quality-medium");
                let q_low = i18n.t("settings-quality-low");
                let q_opts = [
                    (Quality::Auto, q_auto.as_ref()),
                    (Quality::High, q_high.as_ref()),
                    (Quality::Medium, q_med.as_ref()),
                    (Quality::Low, q_low.as_ref()),
                ];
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
        if close_layers {
            state.layers_open = false;
        }
    }

    // 4. Bottom segmented bar (floors | heatmap | walls); wraps on narrow stages
    let floor_head = i18n.t("chrome-floor-head");
    let all_lbl = i18n.t("floors-all");
    let floor_names: Vec<String> = ctx.house.floors.iter().map(short_floor_label).collect();
    let mut floor_labels: Vec<&str> = Vec::with_capacity(floor_names.len() + 1);
    floor_labels.push(all_lbl.as_ref());
    for n in &floor_names {
        floor_labels.push(n.as_str());
    }
    let mut floor_idx = match ctx.active_floor {
        None => 0,
        Some(i) => i + 1,
    };
    let old_floor_idx = floor_idx;

    let heat_head = i18n.t("heat-title");
    let h_off = i18n.t("heat-off");
    let h_temp = i18n.t("heat-temperature");
    let h_hum = i18n.t("heat-humidity");
    let h_co2 = i18n.t("heat-co2");
    let heat_labels = [
        h_off.as_ref(),
        h_temp.as_ref(),
        h_hum.as_ref(),
        h_co2.as_ref(),
    ];
    let mut heat_idx = match prefs.heatmap {
        None => 0,
        Some(HeatValue::Temperature) => 1,
        Some(HeatValue::Humidity) => 2,
        Some(HeatValue::Co2) => 3,
    };

    let walls_head = i18n.t("chrome-walls-head");
    let w_auto = i18n.t("chrome-walls-auto");
    let w_high = i18n.t("walls-high");
    let w_low = i18n.t("walls-low");
    let wall_labels = [w_auto.as_ref(), w_high.as_ref(), w_low.as_ref()];
    let mut wall_idx = match *wall_mode {
        WallMode::Auto => 0,
        WallMode::AllHigh => 1,
        WallMode::AllLow => 2,
    };

    let bar_pos = pos2(free.center().x, free.max.y - 16.0);
    let max_bar_w = (free.width() - 24.0).max(160.0);
    let bar_resp = egui::Area::new(egui::Id::unique("scene-bottom-bar"))
        .order(egui::Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(bar_pos)
        .fade_in(false)
        .show(egui_ctx, |ui| {
            let mut groups: Vec<Option<(&str, &mut usize, &[&str])>> = Vec::with_capacity(3);
            if ctx.house.floors.len() >= 2 {
                groups.push(Some((floor_head.as_ref(), &mut floor_idx, &floor_labels)));
            }
            groups.push(Some((heat_head.as_ref(), &mut heat_idx, &heat_labels)));
            groups.push(Some((walls_head.as_ref(), &mut wall_idx, &wall_labels)));
            if bp == Breakpoint::Phone {
                // Phone: one horizontally scrolling row
                egui::ScrollArea::horizontal()
                    .max_width(max_bar_w)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let mut bar = SegmentedBar::new("scene-bottom-seg");
                        for (head, idx, labels) in groups.iter_mut().flatten() {
                            bar = bar.group(head, idx, labels);
                        }
                        bar.show(ui);
                    });
                return;
            }
            // Desktop/Compact: as many groups per row as fit, rows centred (spec §5.2)
            let widths: Vec<f32> = groups
                .iter()
                .flatten()
                .map(|(head, idx, labels)| {
                    let mut tmp = **idx;
                    SegmentedBar::new("measure")
                        .group(head, &mut tmp, labels)
                        .width(ui)
                })
                .collect();
            let rows = pack_rows(&widths, BAR_SEP_W, max_bar_w);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for (ri, row) in rows.iter().enumerate() {
                    let mut bar = SegmentedBar::new(("scene-bottom-seg", ri));
                    for &gi in row {
                        if let Some((head, idx, labels)) = groups[gi].take() {
                            bar = bar.group(head, idx, labels);
                        }
                    }
                    bar.show(ui);
                }
            });
        });
    state.bar_rect = Some(bar_resp.response.rect);

    if floor_idx != old_floor_idx {
        out.floor = Some(if floor_idx == 0 {
            None
        } else {
            Some(floor_idx - 1)
        });
    }
    prefs.heatmap = match heat_idx {
        1 => Some(HeatValue::Temperature),
        2 => Some(HeatValue::Humidity),
        3 => Some(HeatValue::Co2),
        _ => None,
    };
    *wall_mode = match wall_idx {
        1 => WallMode::AllHigh,
        2 => WallMode::AllLow,
        _ => WallMode::Auto,
    };

    // 5. Status text (bottom right, mono, faint; hidden on Compact / Phone)
    if bp == Breakpoint::Desktop {
        let status_y = (bar_resp.response.rect.min.y - 12.0).min(free.max.y - 60.0);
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
                                .font(font(Weight::Mono, 11.0))
                                .color(t.faint),
                        );
                    }
                    ui.label(
                        egui::RichText::new(hint.as_ref())
                            .font(font(Weight::Mono, 11.0))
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

/// What joining two single-group bars adds: the separator (hairline plus 2 × 10 px
/// margins) minus the two 3-px insets the bars no longer need.
const BAR_SEP_W: f32 = 15.0;

/// Packs groups of `widths` greedily, in order, into rows no wider than `max` (a group
/// wider than `max` gets a row of its own).
pub fn pack_rows(widths: &[f32], sep: f32, max: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut w = 0.0;
    for (i, &gw) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if w + sep + gw <= max => {
                row.push(i);
                w += sep + gw;
            }
            _ => {
                rows.push(vec![i]);
                w = gw;
            }
        }
    }
    rows
}
