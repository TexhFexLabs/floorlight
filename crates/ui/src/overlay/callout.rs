//! The callout look of device overlays (P8.2.4, design spec §5.2): a status dot at the
//! anchor, a hairline leader up to a glass pill with an icon disc in the status colour, the
//! name and a sub line. With more than one sub line (the station) the pill becomes a
//! rounded card. Room labels use [`halo_text`]: eyebrow caps with a soft `bg` halo.

use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::text::{Weight, font};

/// The leader line's length between the anchor dot and the pill, logical px.
pub const LEADER_PX: f32 = 22.0;
/// The gap between the anchor and the pill's bottom edge.
pub const RISE_PX: f32 = LEADER_PX + 2.0;
/// How far the pill reaches past the anchor on the leader's side.
pub const OVERHANG_PX: f32 = 14.0;
/// The widest a callout gets; longer names are cut.
pub const MAX_WIDTH: f32 = 196.0;
const PAD: f32 = 4.0;
const DISC: f32 = 26.0;
const GAP: f32 = 9.0;
const PAD_RIGHT: f32 = 14.0;
const LINE_PX: f32 = 14.5;

/// The layout size of a callout with `lines` sub lines (the widest it may paint).
pub fn size(lines: usize) -> egui::Vec2 {
    vec2(MAX_WIDTH, height(lines))
}

fn height(lines: usize) -> f32 {
    if lines <= 1 {
        PAD * 2.0 + DISC
    } else {
        PAD * 2.0 + 8.0 + 16.0 + LINE_PX * lines as f32
    }
}

/// The pill's centre for an anchor projected to `anchor` (screen px): above it, reaching
/// [`OVERHANG_PX`] past it to the left (primary) or, `mirrored`, to the right.
pub fn centre(anchor: glam::Vec2, size: glam::Vec2, mirrored: bool) -> glam::Vec2 {
    let dx = size.x * 0.5 - OVERHANG_PX;
    glam::Vec2::new(
        anchor.x + if mirrored { -dx } else { dx },
        anchor.y - RISE_PX - size.y * 0.5,
    )
}

/// What a callout shows.
pub struct Callout<'a> {
    pub icon: Icon,
    /// The disc and anchor dot colour (`text` for a neutral device, else the status colour).
    pub tone: Color32,
    /// A status border (warn/alert) instead of the `line2` hairline.
    pub border: Option<Color32>,
    pub name: &'a str,
    pub lines: &'a [&'a str],
}

/// What the user did with a callout.
pub struct CalloutResponse {
    /// The pill outside the disc.
    pub body: egui::Response,
    /// The icon disc (a control on media callouts).
    pub disc: egui::Response,
}

/// Paints `c` in the overlay area of `ui` (whose max rect is the layout rect), with the
/// leader from `anchor`. `mirrored` aligns the pill to the right edge of the rect.
pub fn show(
    ui: &mut Ui,
    salt: (&'static str, u32),
    anchor: Pos2,
    mirrored: bool,
    c: &Callout<'_>,
) -> CalloutResponse {
    let t = crate::ds::tokens(ui.ctx());
    let area = ui.max_rect();
    let name_font = font(Weight::Medium, t.size.body);
    let sub_font = font(Weight::Regular, t.size.small);
    let text_max = MAX_WIDTH - PAD - DISC - GAP - PAD_RIGHT;
    let fonts_galley = |text: &str, f: &egui::FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), f.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_max);
        ui.fonts_mut(|fo| fo.layout_job(job))
    };
    let name = fonts_galley(c.name, &name_font, t.text);
    let mut text_w = name.size().x;
    let subs: Vec<_> = c
        .lines
        .iter()
        .map(|l| {
            let g = fonts_galley(l, &sub_font, t.dim);
            text_w = text_w.max(g.size().x);
            g
        })
        .collect();
    let w = (PAD + DISC + GAP + text_w + PAD_RIGHT).min(area.width());
    let h = height(c.lines.len());
    let x = if mirrored { area.max.x - w } else { area.min.x };
    let rect = Rect::from_min_size(pos2(x, area.max.y - h), vec2(w, h));
    let card = c.lines.len() > 1;
    let radius = if card { t.radius.section } else { h * 0.5 };

    let painter = ui.painter().clone();
    // leader and anchor dot in the underlay, under every callout pill (preview 5)
    let mut under = super::underlay_painter(ui.ctx()).with_clip_rect(ui.clip_rect());
    under.set_opacity(ui.opacity());
    let foot = anchor - vec2(0.0, 3.0);
    under.line_segment(
        [foot, pos2(anchor.x, rect.max.y)],
        Stroke::new(1.0, t.line2),
    );
    under.circle_filled(anchor, 6.0, t.bg);
    under.circle_filled(anchor, 3.0, c.tone);

    crate::ds::surfaces::paint_glass(ui, rect, radius, false);
    let body = ui.interact(rect, egui::Id::unique(salt), Sense::click());
    if let Some(b) = c.border {
        // Expressive: a warning glow pulses three times, then the border stays (P8.8.3)
        let glow =
            crate::ds::motion::pulse(ui.ctx(), egui::Id::unique((salt.0, salt.1, "pulse")), true);
        if glow > 0.0 {
            painter.rect_stroke(
                rect.expand(1.0 + 3.0 * glow),
                radius + 1.0 + 3.0 * glow,
                Stroke::new(2.0, c.tone.gamma_multiply(0.55 * glow)),
                StrokeKind::Outside,
            );
        }
        painter.rect_stroke(rect, radius, Stroke::new(1.0, b), StrokeKind::Inside);
    } else if body.hovered() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, t.dim.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
    }
    let disc_c = if card {
        pos2(
            rect.min.x + PAD + 4.0 + DISC * 0.5,
            rect.min.y + PAD + 4.0 + DISC * 0.5,
        )
    } else {
        pos2(rect.min.x + PAD + DISC * 0.5, rect.center().y)
    };
    let disc_rect = Rect::from_center_size(disc_c, Vec2::splat(DISC));
    let disc = ui.interact(
        disc_rect,
        egui::Id::unique((salt.0, salt.1, "disc")),
        Sense::click(),
    );
    painter.circle_filled(disc_c, DISC * 0.5, c.tone);
    icon::paint(
        &painter,
        c.icon,
        Rect::from_center_size(disc_c, Vec2::splat(13.0)),
        t.bg,
        2.2,
    );
    let tx = disc_rect.max.x + GAP;
    let block_h = name.size().y + subs.iter().map(|g| g.size().y).sum::<f32>();
    let mut y = if card {
        rect.min.y + PAD + 6.0
    } else {
        rect.center().y - block_h * 0.5
    };
    painter.galley(pos2(tx, y), name.clone(), t.text);
    y += name.size().y;
    for g in subs {
        painter.galley(pos2(tx, y), g.clone(), t.dim);
        y += g.size().y;
    }
    ui.advance_cursor_after_rect(rect);
    CalloutResponse {
        body: body.on_hover_cursor(egui::CursorIcon::PointingHand),
        disc,
    }
}

/// The colour of a status-tinted callout border (45 % of the status colour, as the mockup).
pub fn status_border(status: Color32) -> Color32 {
    status.gamma_multiply(0.45)
}

/// Paints `galley` at `pos` with a soft halo in `bg` (egui has no text shadow; spec §4.2),
/// then the text itself in `color`.
pub fn halo_text(
    painter: &egui::Painter,
    pos: Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    bg: Color32,
    color: Color32,
) {
    let halo = bg.gamma_multiply(0.35);
    for (dx, dy) in [
        (-1.5, 0.0),
        (1.5, 0.0),
        (0.0, -1.5),
        (0.0, 1.5),
        (-1.0, -1.0),
        (1.0, -1.0),
        (-1.0, 1.0),
        (1.0, 1.0),
    ] {
        painter.galley_with_override_text_color(pos + vec2(dx, dy), galley.clone(), halo);
    }
    painter.galley_with_override_text_color(pos, galley.clone(), color);
}

/// [`halo_text`] that keeps the galley's own section colours (a value with a faint unit).
pub fn halo_text_keep(
    painter: &egui::Painter,
    pos: Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    bg: Color32,
) {
    let halo = bg.gamma_multiply(0.35);
    for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
        painter.galley_with_override_text_color(pos + vec2(dx, dy), galley.clone(), halo);
    }
    painter.galley(pos, galley.clone(), Color32::PLACEHOLDER);
}
