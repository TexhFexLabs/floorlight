//! The detail panel (ADR 0012, P2.1.5; frame v2 in P8.4.1, design spec §5.2): a glass
//! panel docked left on Desktop (the stage starts right of it), a bottom sheet on Compact
//! and Phone. Header with the kind, "Lamp 1 of 9" and prev / next, the title, sub line and
//! chips, the kind's controls, the room's sensors and "Changed 3 min ago".

use floorlight_core::{SLIDER_MIN_INTERVAL_MS, Throttle};
use floorlight_house::ObjectId;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, attr};

use crate::I18n;
use crate::devices::{DeviceKind, PanelCtx};

/// Where the panel sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelLayout {
    /// Docked left inside the stage (Desktop).
    Side,
    /// A bottom sheet (Compact and Phone).
    BottomSheet,
}

/// The docked panel's width and its gap to the rail and the bottom (the mockup's 330 / 20).
pub const PANEL_W: f32 = 330.0;
pub const PANEL_GAP: f32 = 20.0;

impl PanelLayout {
    /// Desktop docks the panel, every other breakpoint uses a sheet.
    pub fn for_size(w: f32, h: f32) -> Self {
        match crate::ds::layout::Breakpoint::of(egui::vec2(w, h)) {
            crate::ds::layout::Breakpoint::Desktop => Self::Side,
            _ => Self::BottomSheet,
        }
    }
}

/// One sensor row of "In the room".
#[derive(Clone, Debug, Default)]
pub struct RoomRow {
    pub label: String,
    pub sub: String,
    pub value: String,
    /// The recent history (oldest first), empty without one.
    pub spark: Vec<f32>,
}

/// What the frame around the kind's controls shows (built by the shell).
#[derive(Clone, Debug, Default)]
pub struct PanelInfo {
    pub icon: Option<crate::ds::icon::Icon>,
    /// "Lamp 1 of 9".
    pub position: Option<String>,
    /// "Living · On · 78 %".
    pub sub: String,
    /// The entity id (mono) first, then capabilities.
    pub chips: Vec<String>,
    /// "In the room · Living" and its rows.
    pub room: Option<(String, Vec<RoomRow>)>,
    /// "Changed 3 min ago".
    pub changed: Option<String>,
    pub hint: Option<String>,
    /// Docked: the panel's top edge (under the title block).
    pub top: Option<f32>,
}

/// "Changed 3 min ago" from an entity's `last_changed` (unix seconds); `None` when unknown.
pub fn changed_ago(i18n: &I18n, last_changed_s: f64, now_unix_ms: u64) -> Option<String> {
    if !last_changed_s.is_finite() || last_changed_s <= 0.0 {
        return None;
    }
    let secs = (now_unix_ms as f64 / 1000.0 - last_changed_s).max(0.0);
    let mut args = crate::FluentArgs::new();
    let key = if secs < 60.0 {
        "panel-changed-now"
    } else if secs < 3_600.0 {
        args.set("n", (secs / 60.0).floor() as i64);
        "panel-changed-min"
    } else if secs < 86_400.0 {
        args.set("n", (secs / 3_600.0).floor() as i64);
        "panel-changed-h"
    } else {
        args.set("n", (secs / 86_400.0).floor() as i64);
        "panel-changed-d"
    };
    Some(i18n.t_args(key, Some(&args)).into_owned())
}

/// Per-panel interaction state the stateless device kinds keep between frames: slider
/// throttles and the value under the finger while dragging.
#[derive(Clone, Debug)]
pub struct PanelMemory {
    pub brightness: Throttle<f64>,
    pub kelvin: Throttle<f64>,
    pub hs: Throttle<[f64; 2]>,
    pub local_brightness: Option<f64>,
    pub local_kelvin: Option<f64>,
    pub local_hs: Option<[f64; 2]>,
    /// Media volume (P4.2.1).
    pub volume: Throttle<f64>,
    pub local_volume: Option<f64>,
    /// The media source menu is open (P8.4.3).
    pub source_menu: bool,
    /// Cover position, climate setpoint, fan speed (P7.1.1, P7.1.2).
    pub position: Throttle<f64>,
    pub local_position: Option<f64>,
    pub setpoint: Throttle<f64>,
    pub local_setpoint: Option<f64>,
    pub speed: Throttle<f64>,
    pub local_speed: Option<f64>,
    /// A media player's "Sound" section is open, its slider and select menu (P8.G.5).
    pub sound_open: bool,
    pub number_throttle: Throttle<f64>,
    pub local_number: Option<(floorlight_protocol::EntityRef, f64)>,
    pub select_menu: Option<floorlight_protocol::EntityRef>,
}

impl Default for PanelMemory {
    fn default() -> Self {
        Self {
            brightness: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            kelvin: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            hs: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_brightness: None,
            local_kelvin: None,
            local_hs: None,
            volume: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_volume: None,
            source_menu: false,
            position: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_position: None,
            setpoint: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_setpoint: None,
            speed: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_speed: None,
            sound_open: false,
            number_throttle: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_number: None,
            select_menu: None,
        }
    }
}

impl PanelMemory {
    /// Drops every pending value and drag (the connection dropped: no command queue).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What the panel shows.
pub struct PanelTarget<'a> {
    pub id: &'a EntityRef,
    pub state: &'a EntityState,
    pub kind: &'a dyn DeviceKind,
    /// The entity's artwork, if any (media players).
    pub artwork: Option<egui::TextureId>,
    /// Every entity (media groups).
    pub replica: Option<&'a floorlight_core::Replica>,
    /// The object's assigned remote, if any.
    pub object_remote: Option<&'a EntityRef>,
    /// A camera's snapshot facts (1.3).
    pub camera: Option<crate::devices::CameraInfo>,
}

/// What the panel produced in one frame.
#[derive(Debug)]
pub struct PanelOutput {
    pub commands: Vec<Command>,
    /// The user closed the panel.
    pub close: bool,
    /// Where the panel was drawn (logical px).
    pub rect: egui::Rect,
    /// Prev (−1) / next (+1) through the same kind.
    pub step: Option<i8>,
    /// The next button (tests).
    pub next_rect: Option<egui::Rect>,
}

/// An open detail panel.
#[derive(Debug)]
pub struct DetailPanel {
    pub object: ObjectId,
    pub memory: PanelMemory,
    /// The bound entity's id while HA does not know it (the panel names it, P5.F.5).
    pub missing: Option<String>,
    /// The bottom sheet's snap state (Compact and Phone).
    pub sheet: crate::ds::surfaces::SheetState,
}

/// The entity's display name: `friendly_name`, else the entity id.
pub fn display_name<'a>(id: &'a EntityRef, state: &'a EntityState) -> &'a str {
    match attr(&state.attributes, "friendly_name") {
        Some(AttrValue::Str(s)) => s,
        _ => id.id.as_str(),
    }
}

impl DetailPanel {
    pub fn new(object: ObjectId) -> Self {
        Self {
            object,
            memory: PanelMemory::default(),
            missing: None,
            sheet: crate::ds::surfaces::SheetState::default(),
        }
    }

    /// Draws the panel. `target` is `None` when the entity is gone; `enabled` is `false`
    /// while disconnected (controls stay visible but disabled).
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        layout: PanelLayout,
        target: Option<PanelTarget<'_>>,
        info: &PanelInfo,
        i18n: &I18n,
        now_ms: u64,
        enabled: bool,
    ) -> PanelOutput {
        if !enabled {
            // disconnected: no command queue (SPEC §9), so a pending slider value is dropped
            self.memory.reset();
        }
        let title = target
            .as_ref()
            .map(|t| display_name(t.id, t.state))
            .or(self.missing.as_deref())
            .unwrap_or("")
            .to_owned();
        let memory = &mut self.memory;
        let missing = self.missing.as_deref();
        let mut content = |ui: &mut egui::Ui, out: &mut PanelOutput| {
            device_content(ui, &target, missing, memory, i18n, now_ms, enabled, out);
        };
        let mut out = frame(
            &mut self.sheet,
            ui,
            layout,
            &title,
            info,
            i18n,
            &mut content,
        );
        if !enabled {
            // nothing goes out while disconnected, not even a final slider value
            out.commands.clear();
        }
        out
    }

    /// Draws the panel frame (header, title, chips, room rows, footer) around `content`
    /// instead of a device kind's controls (the station, P8.4.4).
    pub fn show_custom(
        &mut self,
        ui: &mut egui::Ui,
        layout: PanelLayout,
        title: &str,
        info: &PanelInfo,
        i18n: &I18n,
        content: &mut dyn FnMut(&mut egui::Ui),
    ) -> PanelOutput {
        let mut content = |ui: &mut egui::Ui, _: &mut PanelOutput| content(ui);
        frame(&mut self.sheet, ui, layout, title, info, i18n, &mut content)
    }
}

/// The docked panel or the bottom sheet around [`body`].
fn frame(
    sheet: &mut crate::ds::surfaces::SheetState,
    ui: &mut egui::Ui,
    layout: PanelLayout,
    title: &str,
    info: &PanelInfo,
    i18n: &I18n,
    content: &mut dyn FnMut(&mut egui::Ui, &mut PanelOutput),
) -> PanelOutput {
    let mut out = PanelOutput {
        commands: Vec::new(),
        close: false,
        rect: egui::Rect::NOTHING,
        step: None,
        next_rect: None,
    };
    let t = crate::ds::tokens(ui.ctx());
    match layout {
        PanelLayout::Side => {
            *sheet = Default::default();
            egui::Panel::left("detail-panel")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(PANEL_GAP + PANEL_W)
                .show(ui, |ui| {
                    let col = ui.max_rect();
                    let top = info
                        .top
                        .unwrap_or(col.min.y + 94.0)
                        .clamp(col.min.y + 8.0, (col.max.y - 240.0).max(col.min.y + 8.0));
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(col.min.x + PANEL_GAP, top),
                        egui::pos2(col.max.x, col.max.y - PANEL_GAP),
                    );
                    // the slide in from the left when it opens (200 ms; Reduced fades only)
                    let k = crate::ds::motion::enter(
                        ui.ctx(),
                        egui::Id::unique("detail-panel-enter"),
                        crate::ds::motion::Anim::Panel,
                    );
                    ui.multiply_opacity(k.clamp(0.0, 1.0));
                    let slide = if t.motion == crate::ds::MotionMode::Reduced {
                        0.0
                    } else {
                        (1.0 - k) * (PANEL_GAP + PANEL_W)
                    };
                    let final_rect = rect;
                    let rect = rect.translate(egui::vec2(-slide, 0.0));
                    crate::ds::surfaces::paint_glass(ui, rect, t.radius.panel, true);
                    // the glass takes the pointer: no orbit through the panel
                    ui.interact(
                        rect,
                        egui::Id::unique("detail-panel-body"),
                        egui::Sense::click(),
                    );
                    let mut child = ui.new_child(
                        egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(18.0, 16.0))),
                    );
                    body(&mut child, title, info, i18n, &mut out, content);
                    // layout (overlay clip, pointer routing) uses where it comes to rest
                    out.rect = final_rect;
                });
        }
        PanelLayout::BottomSheet => {
            sheet.open();
            let screen = ui.ctx().content_rect();
            let shown =
                crate::ds::surfaces::Sheet::new("detail-panel", sheet).show(ui.ctx(), |ui| {
                    let r = ui.max_rect();
                    body(ui, title, info, i18n, &mut out, content);
                    r
                });
            match shown {
                Some(r) => {
                    out.rect = egui::Rect::from_min_max(
                        egui::pos2(screen.min.x, r.min.y - 28.0),
                        screen.max,
                    );
                }
                // dragged closed
                None if sheet.snap == crate::ds::surfaces::Snap::Closed && sheet.drag.is_none() => {
                    out.close = true;
                }
                None => {}
            }
        }
    }
    out
}

/// A device kind's controls, or the "entity is gone" line.
#[allow(clippy::too_many_arguments)]
fn device_content(
    ui: &mut egui::Ui,
    target: &Option<PanelTarget<'_>>,
    missing: Option<&str>,
    memory: &mut PanelMemory,
    i18n: &I18n,
    now_ms: u64,
    enabled: bool,
    out: &mut PanelOutput,
) {
    match target {
        Some(tg) => {
            let mut ctx = PanelCtx {
                id: tg.id,
                state: tg.state,
                i18n,
                now_ms,
                enabled,
                memory,
                artwork: tg.artwork,
                replica: tg.replica,
                object_remote: tg.object_remote,
                camera: tg.camera,
            };
            out.commands = tg.kind.panel(ui, &mut ctx);
        }
        None => match missing {
            Some(e) => {
                let mut args = crate::FluentArgs::new();
                args.set("entity", e);
                ui.label(i18n.t_args("panel-entity-missing", Some(&args)));
            }
            None => {
                ui.label(i18n.t("panel-gone"));
            }
        },
    }
}

/// The panel's content: header, title, chips, the kind's controls, room rows, footer.
fn body(
    ui: &mut egui::Ui,
    title: &str,
    info: &PanelInfo,
    i18n: &I18n,
    out: &mut PanelOutput,
    content: &mut dyn FnMut(&mut egui::Ui, &mut PanelOutput),
) {
    use crate::ds::icon::Icon;
    use crate::ds::text;
    let t = crate::ds::tokens(ui.ctx());
    // header: kind icon, "Lamp 1 of 9", prev / next, close
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
        ui.painter().rect(
            r,
            t.radius.button,
            t.card,
            egui::Stroke::new(1.0, t.line2),
            egui::StrokeKind::Inside,
        );
        if let Some(icon) = info.icon {
            crate::ds::icon::paint(ui.painter(), icon, r.shrink(7.0), t.text, 1.8);
        }
        if let Some(p) = &info.position {
            ui.label(text::small(p, &t).color(t.dim));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = crate::ds::widgets::IconButton::new(Icon::X)
                .size(28.0)
                .show(ui)
                .on_hover_text(i18n.t("panel-close"));
            out.close |= close.clicked();
            if info.position.is_some() {
                let next = crate::ds::widgets::IconButton::new(Icon::ChevronRight)
                    .size(28.0)
                    .show(ui)
                    .on_hover_text(i18n.t("panel-next"));
                out.next_rect = Some(next.rect);
                if next.clicked() {
                    out.step = Some(1);
                }
                let prev = crate::ds::widgets::IconButton::new(Icon::ChevronLeft)
                    .size(28.0)
                    .show(ui)
                    .on_hover_text(i18n.t("panel-prev"));
                if prev.clicked() {
                    out.step = Some(-1);
                }
            }
        });
    });
    ui.add_space(t.space[2]);
    ui.add(egui::Label::new(text::display(title, &t, true)).truncate());
    if !info.sub.is_empty() {
        ui.label(text::body(&info.sub, &t).color(t.dim));
    }
    if !info.chips.is_empty() {
        ui.add_space(t.space[1]);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for (i, c) in info.chips.iter().enumerate() {
                let chip = crate::ds::surfaces::Chip::new(c);
                if i == 0 { chip.mono() } else { chip }.show(ui);
            }
        });
    }
    ui.add_space(t.space[3]);
    let footer_h = if info.changed.is_some() || info.hint.is_some() {
        34.0
    } else {
        0.0
    };
    // room for the floating scroll bar, so it never covers right-aligned values
    ui.spacing_mut().scroll.floating_allocated_width = 8.0;
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - footer_h).max(60.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            content(ui, out);
            if let Some((head, rows)) = &info.room
                && !rows.is_empty()
            {
                ui.add_space(t.space[4]);
                ui.label(text::small(head, &t).color(t.dim));
                ui.add_space(t.space[1]);
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        let y = ui.cursor().min.y;
                        let x = ui.max_rect().x_range();
                        ui.painter().hline(x, y, egui::Stroke::new(1.0, t.line));
                    }
                    room_row(ui, row, &t);
                }
            }
        });
    if footer_h > 0.0 {
        let r = ui.available_rect_before_wrap();
        let y = r.max.y - footer_h + 4.0;
        ui.painter()
            .hline(r.x_range(), y, egui::Stroke::new(1.0, t.line));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
            egui::pos2(r.min.x, y + 8.0),
            r.max,
        )));
        child.horizontal(|ui| {
            if let Some(c) = &info.changed {
                ui.label(text::small(c, &t).color(t.faint));
            }
            if let Some(h) = &info.hint {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(text::small(h, &t).color(t.faint)).truncate());
                });
            }
        });
    }
}

/// "Temperature / Climate sensor  ~~~  21.4 °C".
fn room_row(ui: &mut egui::Ui, row: &RoomRow, t: &crate::ds::Tokens) {
    use crate::ds::text;
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(text::body(&row.label, t));
            ui.label(text::small(&row.sub, t).color(t.dim));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(text::mono(&row.value, t));
            if row.spark.len() >= 2 {
                crate::ds::data::Sparkline::new(&row.spark)
                    .color(t.dim)
                    .size(72.0, 18.0)
                    .show(ui);
            }
        });
    });
}
