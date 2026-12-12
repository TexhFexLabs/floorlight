//! The media pill at the bottom of the 3D stage (P8.11.1, ADR 0047, plan decision D35):
//! the player that most recently started playing (or the device's pinned one), with
//! artwork, title, transport, the position in seconds and Group / Source popovers.
//!
//! The pure parts (which player, the interpolated position, whether the seconds tick runs)
//! are tested here; the painting lives in [`show`].

use floorlight_core::Replica;
use floorlight_house::House;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, attr};

use crate::devices::media::{self, is_playing};

/// This device's media pill settings (Settings → This device → Bottom bars).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MediaBarSettings {
    /// Show the pill at all: off by default (owner E7, 2026-12-12); the layers menu and
    /// Settings → Display turn it on.
    pub show: bool,
    /// Always show this player (while it plays or is paused).
    pub pin: Option<EntityRef>,
    /// Players that are not in the house but may be shown (e.g. a phone's Spotify).
    pub extra: Vec<EntityRef>,
}

/// HA's `SEEK` feature bit.
pub const SEEK: u32 = 2;

/// Which popover of the pill is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PillPopover {
    #[default]
    None,
    Volume,
    Group,
    Source,
}

/// The pill's state across frames.
#[derive(Clone, Debug, Default)]
pub struct MediaBar {
    pub settings: MediaBarSettings,
    /// The player the user picked with the chip (among the playing ones).
    pub chosen: Option<EntityRef>,
    /// The player shown in the last frame, and the pill's rect (`None`: hidden).
    pub shown: Option<EntityRef>,
    pub rect: Option<egui::Rect>,
    pub popover: PillPopover,
    /// The volume slider's throttle and drag value.
    pub memory: crate::panel::PanelMemory,
    /// The last seek, shown until HA reports a newer position (P8.G.2).
    pub seek_anchor: Option<SeekAnchor>,
}

fn active(s: &EntityState) -> bool {
    matches!(&*s.state, "playing" | "paused")
}

/// The media players the pill may show: the ones bound in the house, then the extras,
/// each once.
pub fn candidates(house: &House, extra: &[EntityRef]) -> Vec<EntityRef> {
    let mut out: Vec<EntityRef> = Vec::new();
    let bound = house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter_map(|o| o.entity.as_ref())
        .map(floorlight_house::Entity::to_ref);
    for e in bound.chain(extra.iter().cloned()) {
        if e.domain() == "media_player" && !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Every media player the replica knows, with its friendly name, sorted by name (the
/// settings' pin choice).
pub fn players(replica: &Replica) -> Vec<(EntityRef, String)> {
    let mut v: Vec<(EntityRef, String)> = replica
        .entities()
        .filter(|(e, _)| e.domain() == "media_player")
        .map(|(e, s)| {
            let name = media::text(s, "friendly_name").unwrap_or(e.id.as_str());
            (e.clone(), name.to_owned())
        })
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

/// The players among `candidates` that play now, the most recently started first.
pub fn playing(replica: &Replica, candidates: &[EntityRef]) -> Vec<EntityRef> {
    let mut v: Vec<(&EntityRef, f64)> = candidates
        .iter()
        .filter_map(|e| {
            replica
                .view(e)
                .filter(|s| is_playing(s))
                .map(|s| (e, s.last_changed))
        })
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter().map(|(e, _)| e.clone()).collect()
}

impl MediaBar {
    /// The player to show: the pinned one while it plays or is paused; else the one the
    /// chip picked while it plays; else the most recently started of the playing ones;
    /// else the most recently changed paused one. `None` hides the pill.
    pub fn pick(&self, replica: &Replica, candidates: &[EntityRef]) -> Option<EntityRef> {
        if !self.settings.show {
            return None;
        }
        if let Some(p) = &self.settings.pin
            && replica.view(p).is_some_and(active)
        {
            return Some(p.clone());
        }
        if let Some(c) = &self.chosen
            && candidates.contains(c)
            && replica.view(c).is_some_and(is_playing)
        {
            return Some(c.clone());
        }
        if let Some(p) = playing(replica, candidates).into_iter().next() {
            return Some(p);
        }
        candidates
            .iter()
            .filter_map(|e| {
                replica
                    .view(e)
                    .filter(|s| active(s))
                    .map(|s| (e, s.last_changed))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _)| e.clone())
    }
}

fn num(s: &EntityState, key: &str) -> Option<f64> {
    match attr(&s.attributes, key) {
        Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

/// A time as seconds since the Unix epoch: a number, or an ISO 8601 string as HA writes
/// `media_position_updated_at` (`2026-12-01T17:03:38.742987+00:00`).
fn epoch_s(v: &AttrValue) -> Option<f64> {
    match v {
        AttrValue::Num(n) if n.is_finite() => Some(*n),
        AttrValue::Str(s) => parse_iso(s),
        _ => None,
    }
}

fn parse_iso(s: &str) -> Option<f64> {
    let (date, rest) = s.split_once('T')?;
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    // the offset: Z, +hh:mm or -hh:mm after the time
    let (time, offset) = match rest.find(['Z', '+', '-']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "Z"),
    };
    let mut t = time.split(':');
    let (hh, mm): (f64, f64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let ss: f64 = t.next().unwrap_or("0").parse().ok()?;
    let off_s = match offset.as_bytes().first() {
        Some(b'+') | Some(b'-') => {
            let sign = if offset.starts_with('-') { -1.0 } else { 1.0 };
            let (oh, om) = offset[1..].split_once(':').unwrap_or((&offset[1..], "0"));
            sign * (oh.parse::<f64>().ok()? * 3600.0 + om.parse::<f64>().ok()? * 60.0)
        }
        _ => 0.0,
    };
    // days from the civil date (Howard Hinnant's algorithm)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days as f64 * 86_400.0 + hh * 3600.0 + mm * 60.0 + ss - off_s)
}

/// The position and duration in seconds at `now_s` (Unix seconds): `media_position`
/// advanced from `media_position_updated_at` while playing, clamped to the duration.
/// `None` without a duration.
pub fn position_s(state: &EntityState, now_s: f64) -> Option<(f32, f32)> {
    let dur = num(state, "media_duration").filter(|d| *d > 0.0)?;
    let pos = num(state, "media_position").unwrap_or(0.0);
    let pos = if is_playing(state) {
        let at = attr(&state.attributes, "media_position_updated_at")
            .and_then(epoch_s)
            .unwrap_or(state.last_updated);
        pos + (now_s - at).max(0.0)
    } else {
        pos
    };
    Some((pos.clamp(0.0, dur) as f32, dur as f32))
}

/// After a seek the pill keeps the target until HA reports a newer position (P8.G.2):
/// Sonos often sends no `media_position` update after `media_seek`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeekAnchor {
    pub id: EntityRef,
    /// The target position and when it was asked for (Unix seconds).
    pub pos_s: f64,
    pub at_s: f64,
    /// `media_position_updated_at` of the state at the seek.
    pub base_updated: Option<f64>,
}

/// An anchor older than this gives way to HA's position.
const SEEK_ANCHOR_S: f64 = 30.0;

fn position_updated(state: &EntityState) -> Option<f64> {
    attr(&state.attributes, "media_position_updated_at").and_then(epoch_s)
}

impl SeekAnchor {
    pub fn new(id: &EntityRef, state: &EntityState, pos_s: f64, now_s: f64) -> Self {
        Self {
            id: id.clone(),
            pos_s,
            at_s: now_s,
            base_updated: position_updated(state),
        }
    }

    /// Whether the anchor still beats `state`: young, and HA has nothing newer.
    pub fn holds(&self, state: &EntityState, now_s: f64) -> bool {
        let newer = match (position_updated(state), self.base_updated) {
            (Some(u), Some(b)) => u > b,
            (Some(_), None) => true,
            (None, _) => false,
        };
        !newer && (0.0..SEEK_ANCHOR_S).contains(&(now_s - self.at_s))
    }
}

/// [`position_s`] with a seek anchor for player `id`.
pub fn position_with(
    state: &EntityState,
    now_s: f64,
    anchor: Option<&SeekAnchor>,
    id: &EntityRef,
) -> Option<(f32, f32)> {
    let (hs, dur) = position_s(state, now_s)?;
    match anchor.filter(|a| a.id == *id && a.holds(state, now_s)) {
        Some(a) => {
            let pos = if is_playing(state) {
                a.pos_s + (now_s - a.at_s)
            } else {
                a.pos_s
            };
            Some((pos.clamp(0.0, f64::from(dur)) as f32, dur))
        }
        None => Some((hs, dur)),
    }
}

/// Whether the player can seek (`SEEK` in `supported_features`).
pub fn can_seek(state: &EntityState) -> bool {
    num(state, "supported_features").is_some_and(|b| b >= 0.0 && (b as u32) & SEEK != 0)
}

/// `media_player.media_seek` to `to_s` seconds.
pub fn seek_command(id: &EntityRef, to_s: f32) -> Command {
    media::call(
        id,
        "media_seek",
        vec![(
            "seek_position".into(),
            AttrValue::Num(f64::from(to_s.max(0.0)).round()),
        )],
        None,
    )
}

/// Whether the pill asks for one UI frame per second: only while the shown player plays
/// with a known duration (there are seconds to show), the pill is visible and the screen
/// is not dimmed (ADR 0047, U30).
pub fn wants_tick(shown: Option<&EntityState>, visible: bool, dimmed: bool) -> bool {
    visible
        && !dimmed
        && shown.is_some_and(|s| is_playing(s) && num(s, "media_duration").is_some_and(|d| d > 0.0))
}

/// `m:ss` (or `h:mm:ss` from one hour).
pub fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// What the shell passes to [`show`].
pub struct PillCtx<'a> {
    pub replica: &'a Replica,
    pub house: &'a House,
    pub i18n: &'a crate::I18n,
    /// The stage area left free by the panels; the pill sits at its bottom centre.
    pub free: egui::Rect,
    pub artwork: Option<egui::TextureId>,
    /// Unix seconds (the wall clock) and the monotonic ms for the volume throttle.
    pub now_s: f64,
    pub now_ms: u64,
    /// The kiosk dimmed the screen: no seconds tick.
    pub dimmed: bool,
    /// The quick pill's width beside it (0: none): the pair is centred together while it
    /// fits (P8.11.2).
    pub beside: f32,
    /// Commands may go out (`AppState::can_command`): a viewer sees the controls
    /// disabled (review M6).
    pub commands: bool,
}

/// The pill's size at a breakpoint: Desktop 560 wide, Compact without the position text.
fn pill_width(bp: crate::ds::layout::Breakpoint, free_w: f32) -> f32 {
    use crate::ds::layout::Breakpoint;
    let w: f32 = match bp {
        Breakpoint::Desktop => 600.0,
        Breakpoint::Compact => 460.0,
        Breakpoint::Phone => 360.0,
    };
    w.min(free_w - 32.0).max(240.0)
}

/// Paints the pill and returns the commands its controls issued. A hidden pill paints
/// nothing and leaves `bar.rect` `None`.
#[allow(clippy::too_many_lines)]
pub fn show(ctx: &egui::Context, bar: &mut MediaBar, c: PillCtx<'_>) -> Vec<Command> {
    use crate::ds::icon::Icon;
    use crate::ds::surfaces::{Popover, PopoverPlace};
    use crate::ds::widgets::{IconButton, MenuItem};
    let mut out = Vec::new();
    if !c.commands {
        // a viewer opens no source or group menu (review M6)
        bar.popover = PillPopover::None;
    }
    let cands = candidates(c.house, &bar.settings.extra);
    let pick = bar.pick(c.replica, &cands);
    bar.shown.clone_from(&pick);
    let Some((id, state)) = pick.and_then(|id| c.replica.view(&id).cloned().map(|s| (id, s)))
    else {
        bar.rect = None;
        bar.popover = PillPopover::None;
        return out;
    };
    let t = crate::ds::tokens(ctx);
    let bp = crate::ds::layout::Breakpoint::of(ctx.content_rect().size());
    let compact = bp != crate::ds::layout::Breakpoint::Desktop;
    // 1.1.1: on a phone a compact bar across the screen (no timeline, group or source;
    // those stay in the detail panel)
    let phone = bp == crate::ds::layout::Breakpoint::Phone;
    // the play circle is a touch target (44 px with fingers): the bar fits it plus a margin
    let h = if phone {
        t.touch(28.0) + 12.0
    } else {
        t.touch(52.0)
    };
    let w = if phone {
        (c.free.width() - 24.0).max(200.0)
    } else {
        pill_width(bp, c.free.width())
    };
    // centre the media and quick pills as a pair; the right 96 px stay for the floor stack
    let pair = w + if c.beside > 0.0 { 12.0 + c.beside } else { 0.0 };
    let room = c.free.width() - 2.0 * 96.0;
    let cx = if c.beside > 0.0 && pair <= room {
        c.free.center().x - (pair - w) / 2.0
    } else if c.beside > 0.0 {
        // too wide together: the media pill as far left as it may go
        (c.free.min.x + 16.0 + w / 2.0)
            .max(c.free.center().x - (c.free.width() / 2.0 - 16.0 - w / 2.0))
    } else {
        c.free.center().x
    };
    let rect = egui::Rect::from_center_size(
        egui::pos2(
            if phone { c.free.center().x } else { cx },
            c.free.max.y - if phone { 12.0 } else { 16.0 } - h / 2.0,
        ),
        egui::vec2(w, h),
    );
    bar.rect = Some(rect);
    let ctl = media::media_controls(&state);
    let now_playing = playing(c.replica, &cands);
    let mut anchors: [Option<egui::Rect>; 3] = [None; 3];
    egui::Area::new(egui::Id::unique("media-pill"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            crate::ds::surfaces::paint_glass(ui, rect, h / 2.0, true);
            let inner = rect.shrink2(if phone {
                egui::vec2(8.0, 6.0)
            } else {
                egui::vec2(10.0, 10.0)
            });
            let mut ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            if !c.commands {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            // artwork, or a disc with the speaker icon
            let art = if phone { 28.0 } else { 32.0 };
            let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(art), egui::Sense::hover());
            match c.artwork {
                Some(tex) => {
                    egui::Image::new((tex, r.size()))
                        .corner_radius(8.0)
                        .paint_at(&ui, r);
                }
                None => {
                    ui.painter().circle_filled(
                        r.center(),
                        art / 2.0,
                        crate::ds::color::mix_oklab(t.card, t.text, 0.08),
                    );
                    crate::ds::icon::paint(
                        ui.painter(),
                        Icon::Speaker,
                        egui::Rect::from_center_size(r.center(), egui::Vec2::splat(16.0)),
                        t.dim,
                        1.6,
                    );
                }
            }
            // a chip that cycles the playing players (not on a phone: no room)
            if !phone && now_playing.len() > 1 {
                let i = now_playing.iter().position(|p| *p == id).unwrap_or(0);
                let label = format!("{}/{}", i + 1, now_playing.len());
                if crate::ds::surfaces::Chip::new(&label).show(&mut ui).clicked() {
                    bar.chosen = Some(now_playing[(i + 1) % now_playing.len()].clone());
                }
            }
            // the buttons on the right take a fixed width; the text column the rest
            let button = t.touch(28.0);
            let has_group = !phone && !media::group_candidates(c.replica, &id).is_empty();
            let has_source = !phone
                && ctl.source
                && matches!(attr(&state.attributes, "source_list"), Some(AttrValue::List(l)) if !l.is_empty());
            if bar
                .seek_anchor
                .as_ref()
                .is_some_and(|a| a.id != id || !a.holds(&state, c.now_s))
            {
                bar.seek_anchor = None;
            }
            let pos = if phone {
                None
            } else {
                position_with(&state, c.now_s, bar.seek_anchor.as_ref(), &id)
            };
            let pos_w = match pos {
                Some(_) if !compact => 150.0,
                Some(_) => 80.0,
                None => 0.0,
            };
            // a phone has no back button
            let transport = if phone { 2.0 } else { 3.0 };
            let right = button * transport
                + pos_w
                + button * (1.0 + f32::from(u8::from(has_group)) + f32::from(u8::from(has_source)))
                + 8.0 * 6.0;
            let text_w = (ui.available_width() - right).max(60.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, art),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let title = media::text(&state, "media_title")
                        .or(media::text(&state, "app_name"))
                        .unwrap_or("–");
                    ui.add(egui::Label::new(crate::ds::text::body(title, &t)).truncate());
                    let name = media::text(&state, "friendly_name").unwrap_or(id.id.as_str());
                    let sub = match media::text(&state, "media_artist") {
                        Some(a) => format!("{a} · {name}"),
                        None => name.to_owned(),
                    };
                    ui.add(
                        egui::Label::new(crate::ds::text::small(sub, &t).color(t.dim)).truncate(),
                    );
                },
            );
            if !phone {
                let prev = c.i18n.t("panel-media-previous");
                let r = ui.add_enabled_ui(ctl.previous, |ui| {
                    IconButton::new(Icon::SkipBack).size(button).tooltip(&prev).show(ui)
                });
                if r.inner.clicked() {
                    out.push(media::call(&id, "media_previous_track", Vec::new(), None));
                }
            }
            let pp = c.i18n.t("panel-media-play-pause");
            let r = ui.add_enabled_ui(ctl.play || ctl.pause, |ui| {
                IconButton::new(media::play_pause_icon(&state))
                    .primary()
                    .size(button)
                    .tooltip(&pp)
                    .show(ui)
            });
            if r.inner.clicked() {
                out.push(media::play_pause(&id, &state));
            }
            let next = c.i18n.t("panel-media-next");
            let r = ui.add_enabled_ui(ctl.next, |ui| {
                IconButton::new(Icon::SkipForward).size(button).tooltip(&next).show(ui)
            });
            if r.inner.clicked() {
                out.push(media::call(&id, "media_next_track", Vec::new(), None));
            }
            // position: 1:23 ━━○── 3:45 (Compact: the bar only)
            if let Some((p, d)) = pos {
                let mono = egui::FontId::new(t.size.small, egui::FontFamily::Monospace);
                if !compact {
                    ui.label(egui::RichText::new(clock(p)).font(mono.clone()).color(t.dim));
                }
                let bar_w = if compact { pos_w } else { pos_w - 80.0 };
                let seek = can_seek(&state);
                let sense = if seek { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
                let (r, resp) = ui.allocate_exact_size(egui::vec2(bar_w, 14.0), sense);
                let y = r.center().y;
                let k = if d > 0.0 { (p / d).clamp(0.0, 1.0) } else { 0.0 };
                let x = r.min.x + r.width() * k;
                let p_ = ui.painter();
                p_.line_segment(
                    [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
                    egui::Stroke::new(2.0, t.line2),
                );
                p_.line_segment(
                    [egui::pos2(r.min.x, y), egui::pos2(x, y)],
                    egui::Stroke::new(2.0, t.accent),
                );
                p_.circle_filled(egui::pos2(x, y), 4.0, t.accent);
                if seek
                    && (resp.clicked() || resp.drag_stopped())
                    && let Some(at) = resp.interact_pointer_pos()
                {
                    let k = ((at.x - r.min.x) / r.width()).clamp(0.0, 1.0);
                    out.push(seek_command(&id, k * d));
                    bar.seek_anchor = Some(SeekAnchor::new(
                        &id,
                        &state,
                        f64::from(k * d).round(),
                        c.now_s,
                    ));
                }
                if !compact {
                    ui.label(egui::RichText::new(clock(d)).font(mono).color(t.faint));
                }
            }
            let vol = c.i18n.t("panel-volume");
            let r = ui.add_enabled_ui(ctl.volume, |ui| {
                IconButton::new(Icon::Volume2).size(button).tooltip(&vol).show(ui)
            });
            anchors[0] = Some(r.inner.rect);
            if r.inner.clicked() {
                bar.popover = toggle(bar.popover, PillPopover::Volume);
            }
            if has_group {
                let g = c.i18n.t("media-pill-group");
                let r = IconButton::new(Icon::Link).size(button).tooltip(&g).show(&mut ui);
                anchors[1] = Some(r.rect);
                if r.clicked() {
                    bar.popover = toggle(bar.popover, PillPopover::Group);
                }
            }
            if has_source {
                let s = c.i18n.t("media-pill-source");
                let r = IconButton::new(Icon::List).size(button).tooltip(&s).show(&mut ui);
                anchors[2] = Some(r.rect);
                if r.clicked() {
                    bar.popover = toggle(bar.popover, PillPopover::Source);
                }
            }
        });
    // the popovers open above the pill
    let which = bar.popover;
    let anchor = match which {
        PillPopover::Volume => anchors[0],
        PillPopover::Group => anchors[1],
        PillPopover::Source => anchors[2],
        PillPopover::None => None,
    };
    if let Some(anchor) = anchor {
        let mut open = true;
        let vol_label = c.i18n.t("panel-volume");
        Popover::new(("media-pill", which as u8), anchor)
            .width(240.0)
            .place(PopoverPlace::Below)
            .show(ctx, &mut open, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                match which {
                    PillPopover::Volume => media::volume_slider(
                        ui,
                        &mut bar.memory,
                        &id,
                        &state,
                        c.now_ms,
                        &vol_label,
                        &mut out,
                    ),
                    PillPopover::Group => {
                        let cands = media::group_candidates(c.replica, &id);
                        ui.label(crate::ds::text::eyebrow(&c.i18n.t("media-pill-group"), &t));
                        media::group_chips(ui, &id, &state, &cands, &mut out);
                    }
                    PillPopover::Source => {
                        ui.label(crate::ds::text::eyebrow(&c.i18n.t("media-pill-source"), &t));
                        let current = media::text(&state, "source").unwrap_or("");
                        if let Some(AttrValue::List(list)) = attr(&state.attributes, "source_list")
                        {
                            for src in list {
                                let AttrValue::Str(src) = src else { continue };
                                if MenuItem::new(src)
                                    .selected(&**src == current)
                                    .show(ui)
                                    .clicked()
                                    && &**src != current
                                {
                                    out.push(source_command(&id, src));
                                }
                            }
                        }
                    }
                    PillPopover::None => {}
                }
            });
        if !open {
            bar.popover = PillPopover::None;
        }
    }
    // the seconds tick: one UI frame per second while playing (ADR 0047)
    if wants_tick(Some(&state), true, c.dimmed) {
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    out
}

fn toggle(open: PillPopover, want: PillPopover) -> PillPopover {
    if open == want {
        PillPopover::None
    } else {
        want
    }
}

/// `media_player.select_source` with an optimistic `source`.
pub fn source_command(id: &EntityRef, source: &str) -> Command {
    media::call(
        id,
        "select_source",
        vec![("source".into(), AttrValue::Str(source.into()))],
        Some(floorlight_protocol::OptimisticPatch {
            state: None,
            set_attrs: vec![("source".into(), AttrValue::Str(source.into()))],
        }),
    )
}

#[cfg(test)]
mod tests {
    /// A bar the user switched on (it is off by default, owner E7).
    fn shown_bar() -> MediaBar {
        let mut b = MediaBar::default();
        b.settings.show = true;
        b
    }

    use floorlight_protocol::{ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn player(st: &str, changed: f64, extra: Vec<(&str, AttrValue)>) -> EntityState {
        let mut attrs: Vec<(Box<str>, AttrValue)> =
            extra.into_iter().map(|(k, v)| (k.into(), v)).collect();
        attrs.sort_by(|a, b| a.0.cmp(&b.0));
        EntityState {
            state: st.into(),
            attributes: attrs,
            last_changed: changed,
            last_updated: changed,
        }
    }

    fn replica(entities: Vec<(&str, EntityState)>) -> Replica {
        let mut rep = Replica::new();
        rep.apply(
            &ServerMsg::Snapshot {
                entities: entities.into_iter().map(|(id, s)| (r(id), s)).collect(),
            },
            0,
        );
        rep
    }

    #[test]
    fn active_player_is_last_started() {
        let rep = replica(vec![
            ("media_player.a", player("playing", 100.0, vec![])),
            ("media_player.b", player("playing", 200.0, vec![])),
            ("media_player.c", player("paused", 300.0, vec![])),
        ]);
        let c = [
            r("media_player.a"),
            r("media_player.b"),
            r("media_player.c"),
        ];
        let bar = shown_bar();
        assert_eq!(bar.pick(&rep, &c), Some(r("media_player.b")));
        assert_eq!(
            playing(&rep, &c),
            vec![r("media_player.b"), r("media_player.a")]
        );
        // the chip's choice wins while it plays
        let bar = MediaBar {
            chosen: Some(r("media_player.a")),
            ..shown_bar()
        };
        assert_eq!(bar.pick(&rep, &c), Some(r("media_player.a")));
        // nothing playing: the last paused one; nothing at all: hidden
        let rep = replica(vec![
            ("media_player.a", player("paused", 100.0, vec![])),
            ("media_player.b", player("idle", 200.0, vec![])),
        ]);
        assert_eq!(bar.pick(&rep, &c), Some(r("media_player.a")));
        let rep = replica(vec![("media_player.a", player("off", 100.0, vec![]))]);
        assert_eq!(bar.pick(&rep, &c), None);
    }

    #[test]
    fn pinned_player_wins() {
        let rep = replica(vec![
            ("media_player.a", player("playing", 500.0, vec![])),
            ("media_player.pin", player("paused", 100.0, vec![])),
        ]);
        let c = [r("media_player.a")];
        let mut bar = shown_bar();
        bar.settings.pin = Some(r("media_player.pin"));
        assert_eq!(bar.pick(&rep, &c), Some(r("media_player.pin")));
        // an idle pinned player gives way
        let rep = replica(vec![
            ("media_player.a", player("playing", 500.0, vec![])),
            ("media_player.pin", player("idle", 100.0, vec![])),
        ]);
        assert_eq!(bar.pick(&rep, &c), Some(r("media_player.a")));
        // a hidden pill shows nothing
        bar.settings.show = false;
        assert_eq!(bar.pick(&rep, &c), None);
    }

    #[test]
    fn candidates_are_bound_players_and_extras() {
        let mut h =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        h.floors[0].objects[1].entity = Some(floorlight_house::Entity("media_player.tv".into()));
        let c = candidates(
            &h,
            &[r("media_player.phone"), r("media_player.tv"), r("light.x")],
        );
        assert_eq!(c, vec![r("media_player.tv"), r("media_player.phone")]);
    }

    #[test]
    fn position_interpolates() {
        let at = "2026-12-01T10:00:00+00:00";
        let base = parse_iso(at).unwrap();
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_iso("1970-01-02T01:00:00+01:00"), Some(86_400.0));
        let s = player(
            "playing",
            0.0,
            vec![
                ("media_duration", AttrValue::Num(225.0)),
                ("media_position", AttrValue::Num(60.0)),
                ("media_position_updated_at", AttrValue::Str(at.into())),
            ],
        );
        assert_eq!(position_s(&s, base + 23.0), Some((83.0, 225.0)));
        assert_eq!(
            position_s(&s, base + 1000.0),
            Some((225.0, 225.0)),
            "clamped"
        );
        let mut paused = s.clone();
        paused.state = "paused".into();
        assert_eq!(position_s(&paused, base + 23.0), Some((60.0, 225.0)));
        let mut live = s;
        live.attributes.retain(|(k, _)| &**k != "media_duration");
        assert_eq!(position_s(&live, base), None, "no duration, no bar");
        assert_eq!(clock(83.0), "1:23");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    /// P8.G.2: after a seek the pill shows the target and counts on from it until HA
    /// reports a newer position (Sonos often sends none for a while); a newer report wins.
    #[test]
    fn seek_anchor_until_ha_reports() {
        let at = "2026-12-01T10:00:00+00:00";
        let base = parse_iso(at).unwrap();
        let id = r("media_player.a");
        let s = player(
            "playing",
            0.0,
            vec![
                ("media_duration", AttrValue::Num(225.0)),
                ("media_position", AttrValue::Num(10.0)),
                ("media_position_updated_at", AttrValue::Str(at.into())),
            ],
        );
        let anchor = SeekAnchor::new(&id, &s, 60.0, base + 5.0);
        // HA still has the old position: the anchor counts on from 60
        assert_eq!(
            position_with(&s, base + 8.0, Some(&anchor), &id),
            Some((63.0, 225.0))
        );
        // another player ignores it
        assert_eq!(
            position_with(&s, base + 8.0, Some(&anchor), &r("media_player.b")),
            Some((18.0, 225.0))
        );
        // HA reports a newer position: it wins
        let mut newer = s.clone();
        newer
            .attributes
            .retain(|(k, _)| &**k != "media_position_updated_at" && &**k != "media_position");
        newer
            .attributes
            .push(("media_position".into(), AttrValue::Num(61.0)));
        newer.attributes.push((
            "media_position_updated_at".into(),
            AttrValue::Str("2026-12-01T10:00:06+00:00".into()),
        ));
        newer.attributes.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(!anchor.holds(&newer, base + 8.0));
        assert_eq!(
            position_with(&newer, base + 8.0, Some(&anchor), &id),
            Some((63.0, 225.0))
        );
        // an old anchor expires
        assert!(!anchor.holds(&s, base + 5.0 + 31.0));
    }

    #[test]
    fn seek_only_with_feature() {
        let with = player(
            "playing",
            0.0,
            vec![("supported_features", AttrValue::Num(2.0 + 1.0))],
        );
        let without = player(
            "playing",
            0.0,
            vec![("supported_features", AttrValue::Num(1.0))],
        );
        assert!(can_seek(&with));
        assert!(!can_seek(&without));
        let Command::CallService { service, data, .. } = seek_command(&r("media_player.a"), 83.4);
        assert_eq!(&*service, "media_seek");
        assert_eq!(data, vec![("seek_position".into(), AttrValue::Num(83.0))]);
    }

    #[test]
    fn tick_only_while_playing_and_visible() {
        let dur = || vec![("media_duration", AttrValue::Num(200.0))];
        let playing = player("playing", 0.0, dur());
        let paused = player("paused", 0.0, dur());
        let live = player("playing", 0.0, vec![]);
        assert!(!wants_tick(Some(&live), true, false), "no seconds to show");
        assert!(wants_tick(Some(&playing), true, false));
        assert!(!wants_tick(Some(&paused), true, false));
        assert!(!wants_tick(Some(&playing), false, false), "hidden pill");
        assert!(!wants_tick(None, true, false), "nothing shown");
    }

    #[test]
    fn tick_off_when_dimmed() {
        let playing = player(
            "playing",
            0.0,
            vec![("media_duration", AttrValue::Num(200.0))],
        );
        assert!(!wants_tick(Some(&playing), true, true));
    }

    // --- the painted pill

    fn texts(shapes: &[egui::Shape], out: &mut Vec<(String, egui::Rect)>) {
        for s in shapes {
            match s {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                egui::Shape::Vec(v) => texts(v, out),
                _ => {}
            }
        }
    }

    struct Rig {
        ctx: egui::Context,
        house: House,
        rep: Replica,
        i18n: crate::I18n,
        bar: MediaBar,
        commands: bool,
        /// The window (logical px).
        screen: egui::Vec2,
    }

    impl Rig {
        fn new(rep: Replica) -> Self {
            let ctx = egui::Context::default();
            crate::ds::apply(&ctx, &crate::ds::Tokens::fallback(), egui::Visuals::dark());
            let mut house = floorlight_house::from_ron_str(include_str!(
                "../../../examples/houses/minimal.ron"
            ))
            .unwrap();
            house.floors[0].objects[1].entity =
                Some(floorlight_house::Entity("media_player.sonos".into()));
            Self {
                ctx,
                house,
                rep,
                i18n: crate::I18n::new("en"),
                bar: shown_bar(),
                commands: true,
                screen: egui::vec2(1440.0, 900.0),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> (Vec<Command>, Vec<(String, egui::Rect)>) {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.screen)),
                events,
                ..Default::default()
            };
            let mut cmds = Vec::new();
            let mut out = self.ctx.run_ui(raw, |ui| {
                cmds = show(
                    ui.ctx(),
                    &mut self.bar,
                    PillCtx {
                        replica: &self.rep,
                        house: &self.house,
                        i18n: &self.i18n,
                        free: if self.screen.x < 600.0 {
                            egui::Rect::from_min_size(egui::Pos2::ZERO, self.screen)
                        } else {
                            egui::Rect::from_min_size(
                                egui::pos2(64.0, 56.0),
                                egui::vec2(1376.0, 844.0),
                            )
                        },
                        artwork: None,
                        now_s: 1000.0,
                        now_ms: 0,
                        dimmed: false,
                        beside: 0.0,
                        commands: self.commands,
                    },
                );
            });
            out.textures_delta.clear();
            let shapes: Vec<_> = out.shapes.into_iter().map(|c| c.shape).collect();
            let mut t = Vec::new();
            texts(&shapes, &mut t);
            (cmds, t)
        }

        /// Clicks the painted text `label` and returns the commands of the release frame.
        fn click(&mut self, label: &str) -> Vec<Command> {
            // new areas and popovers paint from their second frame on
            self.frame(Vec::new());
            self.frame(Vec::new());
            let (_, t) = self.frame(Vec::new());
            let at = t
                .iter()
                .find(|(s, _)| s == label)
                .unwrap_or_else(|| panic!("{label} not painted: {t:?}"))
                .1
                .center();
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![egui::Event::PointerMoved(at), press(true)]);
            self.frame(vec![press(false)]).0
        }
    }

    fn sonos(st: &str, members: &[&str]) -> EntityState {
        player(
            st,
            900.0,
            vec![
                ("friendly_name", AttrValue::Str("Wohnzimmer".into())),
                ("media_title", AttrValue::Str("Song".into())),
                (
                    "supported_features",
                    AttrValue::Num(f64::from(2048 + 16384 + 1 + 4)),
                ),
                ("source", AttrValue::Str("Radio".into())),
                (
                    "source_list",
                    AttrValue::List(vec![
                        AttrValue::Str("Radio".into()),
                        AttrValue::Str("TV".into()),
                    ]),
                ),
                (
                    "group_members",
                    AttrValue::List(
                        members
                            .iter()
                            .map(|m| AttrValue::Str((*m).into()))
                            .collect(),
                    ),
                ),
            ],
        )
    }

    fn kitchen() -> EntityState {
        player(
            "idle",
            0.0,
            vec![
                ("friendly_name", AttrValue::Str("Kitchen".into())),
                (
                    "group_members",
                    AttrValue::List(vec![AttrValue::Str("media_player.kitchen".into())]),
                ),
            ],
        )
    }

    fn service(c: &Command) -> (&str, &str) {
        let Command::CallService {
            service, target, ..
        } = c;
        (service, target.id.as_str())
    }

    /// 1.1.1: on a phone the pill is a compact bar across the screen: lower, no timeline,
    /// no group or source buttons (those stay in the detail panel), the title readable.
    #[test]
    fn phone_pill_is_compact() {
        let mut rig = Rig::new(replica(vec![(
            "media_player.sonos",
            sonos("playing", &["media_player.sonos"]),
        )]));
        rig.frame(Vec::new());
        let desk = rig.bar.rect.expect("shown");
        rig.screen = egui::vec2(390.0, 844.0);
        rig.frame(Vec::new());
        let (_, texts) = rig.frame(Vec::new());
        let phone = rig.bar.rect.expect("shown");
        assert!(phone.height() < desk.height(), "{phone:?} vs {desk:?}");
        assert!(
            phone.width() >= 390.0 - 32.0 && phone.max.x <= 390.0,
            "{phone:?}"
        );
        assert!(
            !texts.iter().any(|(s, _)| s.contains(':')),
            "no timeline on the phone: {texts:?}"
        );
    }

    #[test]
    fn group_popover_joins_and_unjoins() {
        let mut rig = Rig::new(replica(vec![
            (
                "media_player.sonos",
                sonos("playing", &["media_player.sonos"]),
            ),
            ("media_player.kitchen", kitchen()),
        ]));
        rig.bar.popover = PillPopover::Group;
        let cmds = rig.click("Kitchen");
        assert_eq!(
            cmds.iter().map(service).collect::<Vec<_>>(),
            [("join", "media_player.sonos")]
        );
        // grouped: the same chip unjoins the kitchen
        rig.rep = replica(vec![
            (
                "media_player.sonos",
                sonos("playing", &["media_player.sonos", "media_player.kitchen"]),
            ),
            ("media_player.kitchen", kitchen()),
        ]);
        rig.bar.popover = PillPopover::Group;
        let cmds = rig.click("Kitchen");
        assert_eq!(
            cmds.iter().map(service).collect::<Vec<_>>(),
            [("unjoin", "media_player.kitchen")]
        );
    }

    #[test]
    fn source_popover_selects() {
        let mut rig = Rig::new(replica(vec![(
            "media_player.sonos",
            sonos("playing", &["media_player.sonos"]),
        )]));
        rig.bar.popover = PillPopover::Source;
        let cmds = rig.click("TV");
        assert_eq!(
            cmds.iter().map(service).collect::<Vec<_>>(),
            [("select_source", "media_player.sonos")]
        );
    }

    /// Review M6: a viewer's pill issues nothing, not even from an open popover.
    #[test]
    fn viewer_pill_sends_nothing() {
        let mut rig = Rig::new(replica(vec![(
            "media_player.sonos",
            sonos("playing", &["media_player.sonos"]),
        )]));
        rig.commands = false;
        rig.bar.popover = PillPopover::Source;
        for _ in 0..3 {
            let (cmds, texts) = rig.frame(Vec::new());
            assert!(cmds.is_empty());
            assert!(!texts.iter().any(|(s, _)| s == "TV"), "{texts:?}");
        }
        assert_eq!(rig.bar.popover, PillPopover::None);
    }

    #[test]
    fn hidden_pill_frees_space() {
        let mut rig = Rig::new(replica(vec![(
            "media_player.sonos",
            sonos("playing", &["media_player.sonos"]),
        )]));
        rig.frame(Vec::new());
        let (_, t) = rig.frame(Vec::new());
        assert!(rig.bar.rect.is_some());
        assert!(t.iter().any(|(s, _)| s == "Song"), "the title is painted");
        // hidden by the device, or nothing playing: no pill, no rect
        rig.bar.settings.show = false;
        let (_, t) = rig.frame(Vec::new());
        assert!(rig.bar.rect.is_none() && !t.iter().any(|(s, _)| s == "Song"));
        rig.bar.settings.show = true;
        rig.rep = replica(vec![("media_player.sonos", sonos("idle", &[]))]);
        rig.frame(Vec::new());
        assert!(rig.bar.rect.is_none());
    }
}
