//! Media players (P4.2.1): the object glows while playing, a tap plays or pauses, and the
//! panel has artwork, title, artist and the controls the player supports.

use std::sync::Arc;

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{
    AttrValue, Attributes, Command, EntityRef, EntityState, OptimisticPatch, attr,
};

use super::{DeviceKind, PanelCtx};
use crate::panel::PanelMemory;

/// HA's `MediaPlayerEntityFeature` bits.
pub mod feature {
    pub const PAUSE: u32 = 1;
    pub const VOLUME_SET: u32 = 4;
    pub const PREVIOUS_TRACK: u32 = 16;
    pub const NEXT_TRACK: u32 = 32;
    pub const SELECT_SOURCE: u32 = 2048;
    pub const PLAY: u32 = 16384;
}

/// The glow of a playing player (linear RGB × intensity).
pub const PLAYING_GLOW: [f32; 4] = [0.25, 0.55, 1.0, 0.8];

pub struct Media;

/// What a player supports, from `supported_features`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaControls {
    pub play: bool,
    pub pause: bool,
    pub volume: bool,
    pub previous: bool,
    pub next: bool,
    pub source: bool,
}

pub fn media_controls(state: &EntityState) -> MediaControls {
    let bits = match attr(&state.attributes, "supported_features") {
        Some(AttrValue::Num(v)) if v.is_finite() && *v >= 0.0 => *v as u32,
        _ => 0,
    };
    let has = |b: u32| bits & b != 0;
    MediaControls {
        play: has(feature::PLAY),
        pause: has(feature::PAUSE),
        volume: has(feature::VOLUME_SET),
        previous: has(feature::PREVIOUS_TRACK),
        next: has(feature::NEXT_TRACK),
        source: has(feature::SELECT_SOURCE),
    }
}

/// A string attribute.
pub fn text<'a>(state: &'a EntityState, key: &str) -> Option<&'a str> {
    match attr(&state.attributes, key) {
        Some(AttrValue::Str(s)) if !s.is_empty() => Some(s),
        _ => None,
    }
}

/// Whether the player is playing.
pub fn is_playing(state: &EntityState) -> bool {
    &*state.state == "playing"
}

pub(crate) fn call(
    id: &EntityRef,
    service: &str,
    data: Attributes,
    optimistic: Option<OptimisticPatch>,
) -> Command {
    Command::CallService {
        domain: "media_player".into(),
        service: service.into(),
        target: id.clone(),
        data,
        optimistic,
    }
}

/// Play/pause with the optimistic flip `playing` ↔ `paused`.
pub fn play_pause(id: &EntityRef, state: &EntityState) -> Command {
    let next = if is_playing(state) {
        "paused"
    } else {
        "playing"
    };
    call(
        id,
        "media_play_pause",
        Vec::new(),
        Some(OptimisticPatch {
            state: Some(Arc::from(next)),
            set_attrs: Vec::new(),
        }),
    )
}

/// Sets the volume (0–1, two decimals) with an optimistic `volume_level`.
pub fn volume_command(id: &EntityRef, level: f64) -> Command {
    let level = (level.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    call(
        id,
        "volume_set",
        vec![("volume_level".into(), AttrValue::Num(level))],
        Some(OptimisticPatch {
            state: None,
            set_attrs: vec![("volume_level".into(), AttrValue::Num(level))],
        }),
    )
}

/// A volume slider moved to `v` (`ended`: released): rate-limited like every slider, the
/// final value always goes out.
pub fn volume_input(
    mem: &mut PanelMemory,
    id: &EntityRef,
    v: f64,
    now_ms: u64,
    ended: bool,
    out: &mut Vec<Command>,
) {
    mem.local_volume = Some(v);
    if let Some(x) = mem.volume.offer(v, now_ms) {
        out.push(volume_command(id, x));
    }
    if ended {
        if let Some(x) = mem.volume.finish() {
            out.push(volume_command(id, x));
        }
        mem.local_volume = None;
    }
}

/// The volume as "45 %" and the thin design slider under it.
pub fn volume_slider(
    ui: &mut egui::Ui,
    mem: &mut PanelMemory,
    id: &EntityRef,
    state: &EntityState,
    now_ms: u64,
    label: &str,
    out: &mut Vec<Command>,
) {
    use super::widgets::{label_value, slider};
    let cur = match attr(&state.attributes, "volume_level") {
        Some(AttrValue::Num(v)) if v.is_finite() => *v,
        _ => 0.0,
    };
    let mut v = mem.local_volume.unwrap_or(cur).clamp(0.0, 1.0);
    label_value(ui, label, Some(&format!("{:.0} %", v * 100.0)));
    let r = slider(ui, &mut v, 0.0..=1.0, crate::ds::widgets::SliderStyle::Thin);
    let ended = r.drag_stopped() || (r.changed() && !r.dragged());
    if r.changed() || ended {
        volume_input(mem, id, v, now_ms, ended, out);
    }
}

/// The players `state` is grouped with (`group_members`; the leader first), or none.
pub fn group_of(state: &EntityState) -> &[AttrValue] {
    match attr(&state.attributes, "group_members") {
        Some(AttrValue::List(m)) => m,
        _ => &[],
    }
}

/// Groups `members` under `leader` (`media_player.join`). No optimistic patch: HA reports
/// the new `group_members` on every member.
pub fn join_command(leader: &EntityRef, members: &[EntityRef]) -> Command {
    let list = members
        .iter()
        .map(|m| AttrValue::Str(m.id.as_str().into()))
        .collect();
    call(
        leader,
        "join",
        vec![("group_members".into(), AttrValue::List(list))],
        None,
    )
}

/// Takes `member` out of its group (`media_player.unjoin`).
pub fn unjoin_command(member: &EntityRef) -> Command {
    call(member, "unjoin", Vec::new(), None)
}

/// A player's group as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouped {
    pub count: usize,
    /// The leader's friendly name (or entity id).
    pub leader: String,
}

/// `id`'s group, if it is in one with at least one other player.
pub fn grouped(replica: &Replica, id: &EntityRef) -> Option<Grouped> {
    let members = group_of(replica.view(id)?);
    if members.len() < 2 {
        return None;
    }
    let AttrValue::Str(leader) = &members[0] else {
        return None;
    };
    let leader_ref = EntityRef::new(id.source, leader);
    let name = replica
        .view(&leader_ref)
        .and_then(|s| text(s, "friendly_name"))
        .unwrap_or(leader);
    Some(Grouped {
        count: members.len(),
        leader: name.to_owned(),
    })
}

/// The players `id` can be grouped with: every other `media_player.*` that reports
/// `group_members` (sorted by entity id), with its name.
pub fn group_candidates(replica: &Replica, id: &EntityRef) -> Vec<(EntityRef, String)> {
    let mut out: Vec<(EntityRef, String)> = replica
        .entities()
        .filter(|(e, s)| {
            *e != id
                && e.domain() == "media_player"
                && attr(&s.attributes, "group_members").is_some()
        })
        .map(|(e, s)| {
            let name = text(s, "friendly_name").unwrap_or(e.id.as_str()).to_owned();
            (e.clone(), name)
        })
        .collect();
    out.sort_by(|a, b| a.0.id.as_str().cmp(b.0.id.as_str()));
    out
}

/// The buttons of the remote pad, in `remote.send_command` names.
pub const REMOTE_PAD: [&str; 8] = [
    "up",
    "down",
    "left",
    "right",
    "select",
    "menu",
    "home",
    "play_pause",
];

/// `remote.send_command` with one command; no optimistic patch.
pub fn remote_command(remote: &EntityRef, name: &str) -> Command {
    Command::CallService {
        domain: "remote".into(),
        service: "send_command".into(),
        target: remote.clone(),
        data: vec![("command".into(), AttrValue::Str(name.into()))],
        optimistic: None,
    }
}

/// The remote of a media player: the explicit one if HA knows it, else
/// `remote.<object id of the player>` (the HA Apple TV integration names both after the
/// device), else none. The device registry is admin-only, so it is not used here.
pub fn sibling_remote(
    replica: &Replica,
    media: &EntityRef,
    explicit: Option<&EntityRef>,
) -> Option<EntityRef> {
    if let Some(e) = explicit.filter(|e| replica.view(e).is_some()) {
        return Some(e.clone());
    }
    let object_id = media.id.as_str().split_once('.')?.1;
    let sibling = EntityRef::new(media.source, &format!("remote.{object_id}"));
    replica.view(&sibling).is_some().then_some(sibling)
}

/// The d-pad as a ring of icon buttons around the OK disc, then menu, home and
/// play/pause in a row (design spec §5.2).
fn remote_pad(ui: &mut egui::Ui, remote: &EntityRef, i18n: &crate::I18n, out: &mut Vec<Command>) {
    use crate::ds::icon::Icon;
    use crate::ds::widgets::{Button, ButtonKind, ButtonSize, IconButton};
    let t = crate::ds::tokens(ui.ctx());
    let button = t.touch(40.0);
    let side = (button * 3.0 + 12.0).max(132.0);
    let (ring, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), side), egui::Sense::hover());
    let ring = egui::Rect::from_center_size(ring.center(), egui::Vec2::splat(side));
    let p = ui.painter();
    p.circle_filled(ring.center(), side / 2.0, t.card);
    p.circle_stroke(
        ring.center(),
        side / 2.0 - 0.5,
        egui::Stroke::new(1.0, t.line),
    );
    let enabled = ui.is_enabled();
    let off = side / 2.0 - button / 2.0 - 4.0;
    let dirs = [
        (
            Icon::ChevronUp,
            egui::vec2(0.0, -off),
            "up",
            "panel-remote-up",
        ),
        (
            Icon::ChevronDown,
            egui::vec2(0.0, off),
            "down",
            "panel-remote-down",
        ),
        (
            Icon::ChevronLeft,
            egui::vec2(-off, 0.0),
            "left",
            "panel-remote-left",
        ),
        (
            Icon::ChevronRight,
            egui::vec2(off, 0.0),
            "right",
            "panel-remote-right",
        ),
    ];
    for (icon, d, name, key) in dirs {
        let r = egui::Rect::from_center_size(ring.center() + d, egui::Vec2::splat(button));
        let tip = i18n.t(key);
        // a child that does not move the parent's cursor (the ring already took its space)
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if !enabled {
            child.disable();
        }
        let clicked = IconButton::new(icon)
            .size(40.0)
            .tooltip(&tip)
            .show(&mut child)
            .clicked();
        if clicked {
            out.push(remote_command(remote, name));
        }
    }
    // the OK disc in the middle
    let ok_side = t.touch(48.0);
    let ok = egui::Rect::from_center_size(ring.center(), egui::Vec2::splat(ok_side));
    let resp = ui.interact(
        ok,
        egui::Id::unique("remote-ok").with(remote.id.as_str()),
        egui::Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "OK"));
    let hover = crate::ds::motion::anim_bool(
        ui.ctx(),
        resp.id.with("hover"),
        resp.hovered(),
        crate::ds::motion::Anim::Fast,
    );
    let p = ui.painter();
    p.circle_filled(
        ok.center(),
        ok_side / 2.0,
        crate::ds::color::mix_oklab(t.panel, t.card, 0.5 + 0.5 * hover),
    );
    p.circle_stroke(
        ok.center(),
        ok_side / 2.0 - 0.5,
        egui::Stroke::new(1.0, t.line2),
    );
    p.text(
        ok.center(),
        egui::Align2::CENTER_CENTER,
        "OK",
        crate::ds::text::font(crate::ds::text::Weight::Medium, t.size.small),
        t.text,
    );
    if resp.clicked() && enabled {
        out.push(remote_command(remote, "select"));
    }
    ui.add_space(t.space[2]);
    let menu = i18n.t("panel-remote-menu");
    // centred under the ring: the menu button (its label + padding), two icon buttons
    let label_w = ui
        .painter()
        .layout_no_wrap(
            menu.to_string(),
            crate::ds::text::font(crate::ds::text::Weight::Regular, t.size.small),
            t.text,
        )
        .size()
        .x;
    let icon = t.touch(28.0);
    let row_w =
        (label_w + 20.0).max(t.touch(28.0)) + 2.0 * icon + 2.0 * ui.spacing().item_spacing.x;
    let pad = ((ui.available_width() - row_w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        if Button::new(&menu)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::S)
            .show(ui)
            .clicked()
        {
            out.push(remote_command(remote, "menu"));
        }
        let home = i18n.t("panel-remote-home");
        if IconButton::new(Icon::House)
            .tooltip(&home)
            .show(ui)
            .clicked()
        {
            out.push(remote_command(remote, "home"));
        }
        let pp = i18n.t("panel-media-play-pause");
        if IconButton::new(Icon::Play).tooltip(&pp).show(ui).clicked() {
            out.push(remote_command(remote, "play_pause"));
        }
    });
}

/// The play/pause button's icon.
pub fn play_pause_icon(state: &EntityState) -> crate::ds::icon::Icon {
    use crate::ds::icon::Icon;
    if is_playing(state) {
        Icon::Pause
    } else {
        Icon::Play
    }
}

impl DeviceKind for Media {
    fn id(&self) -> &'static str {
        "media"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "media_player"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        VisualState {
            emissive: if is_playing(state) {
                PLAYING_GLOW
            } else {
                [0.0; 4]
            },
            ..VisualState::default()
        }
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        let state = replica.view(id)?;
        Some(play_pause(id, state))
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        use super::widgets::{gap, label_value};
        let mut out = Vec::new();
        let (id, state, now, i18n) = (ctx.id, ctx.state, ctx.now_ms, ctx.i18n);
        let c = media_controls(state);
        now_playing(ui, state, ctx.artwork, i18n);
        let mem = &mut *ctx.memory;
        ui.add_enabled_ui(ctx.enabled, |ui| {
            if c.previous || c.next || c.play || c.pause {
                gap(ui);
                transport(ui, id, state, c, i18n, &mut out);
            }
            if c.volume {
                gap(ui);
                volume_slider(ui, mem, id, state, now, &i18n.t("panel-volume"), &mut out);
            }
            if c.source
                && let Some(AttrValue::List(sources)) = attr(&state.attributes, "source_list")
            {
                gap(ui);
                label_value(ui, &i18n.t("panel-source"), None);
                source_select(ui, id, state, sources, mem, &mut out);
            }
            if let Some(replica) = ctx.replica
                && attr(&state.attributes, "group_members").is_some()
            {
                let candidates = group_candidates(replica, id);
                if !candidates.is_empty() {
                    gap(ui);
                    label_value(ui, &i18n.t("panel-group"), None);
                    group_chips(ui, id, state, &candidates, &mut out);
                }
            }
            if let Some(remote) = ctx
                .replica
                .and_then(|r| sibling_remote(r, id, ctx.object_remote))
            {
                gap(ui);
                label_value(ui, &i18n.t("panel-remote"), None);
                remote_pad(ui, &remote, i18n, &mut out);
            }
            // the device's sound settings, collapsed (P8.G.5)
            if let Some(replica) = ctx.replica
                && let Some(controls) = replica.device_controls(id)
            {
                let player = text(state, "friendly_name").unwrap_or_default();
                super::sound::section(ui, replica, player, controls, mem, i18n, now, &mut out);
            }
        });
        out
    }
}

/// The state word of a player ("Playing") and its status colour.
fn state_pill(
    state: &EntityState,
    i18n: &crate::I18n,
    t: &crate::ds::Tokens,
) -> (String, egui::Color32) {
    let (key, color) = match &*state.state {
        "playing" => ("overlay-media-playing", t.ok),
        "paused" => ("overlay-media-paused", t.info),
        "idle" | "standby" | "on" => ("overlay-media-idle", t.dim),
        "off" => ("overlay-media-off", t.dim),
        "unavailable" => ("panel-state-unavailable", t.alert),
        other => return (other.to_owned(), t.dim),
    };
    (i18n.t(key).into_owned(), color)
}

/// The now-playing card: artwork (or the kind icon), the state pill, title, artist and the
/// album or app.
fn now_playing(
    ui: &mut egui::Ui,
    state: &EntityState,
    artwork: Option<egui::TextureId>,
    i18n: &crate::I18n,
) {
    use crate::ds::text;
    let t = crate::ds::tokens(ui.ctx());
    crate::ds::surfaces::Card::new().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let art = 72.0;
            let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(art), egui::Sense::hover());
            let radius = t.radius.input;
            if let Some(tex) = artwork {
                egui::Image::new((tex, r.size()))
                    .corner_radius(radius)
                    .paint_at(ui, r);
            } else {
                ui.painter().rect_filled(
                    r,
                    radius,
                    crate::ds::color::mix_oklab(t.card, t.text, 0.06),
                );
                let icon = if attr(&state.attributes, "device_class")
                    .is_some_and(|v| matches!(v, AttrValue::Str(s) if &**s == "tv"))
                {
                    crate::ds::icon::Icon::Tv
                } else {
                    crate::ds::icon::Icon::Speaker
                };
                crate::ds::icon::paint(
                    ui.painter(),
                    icon,
                    egui::Rect::from_center_size(r.center(), egui::Vec2::splat(28.0)),
                    t.faint,
                    1.6,
                );
            }
            ui.add_space(t.space[2]);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let (word, color) = state_pill(state, i18n, &t);
                crate::ds::surfaces::Pill::new(&word, color).show(ui);
                if let Some(title) = text(state, "media_title") {
                    ui.add(egui::Label::new(text::title(title, &t)).truncate());
                }
                if let Some(artist) = text(state, "media_artist") {
                    ui.add(egui::Label::new(text::small(artist, &t).color(t.dim)).truncate());
                }
                let artist = text(state, "media_artist");
                if let Some(more) = text(state, "media_album_name")
                    .or(text(state, "app_name"))
                    .filter(|m| Some(*m) != artist)
                {
                    ui.add(egui::Label::new(text::small(more, &t).color(t.faint)).truncate());
                }
            });
        });
    });
}

/// Previous, the play/pause disc and next, centred.
fn transport(
    ui: &mut egui::Ui,
    id: &EntityRef,
    state: &EntityState,
    c: MediaControls,
    i18n: &crate::I18n,
    out: &mut Vec<Command>,
) {
    use crate::ds::icon::Icon;
    use crate::ds::widgets::IconButton;
    let t = crate::ds::tokens(ui.ctx());
    let side = t.touch(40.0);
    let disc = t.touch(52.0);
    let gap = t.space[3];
    let w = side * 2.0 + disc + gap * 2.0;
    let pad = ((ui.available_width() - w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_space(pad - gap);
        let prev = i18n.t("panel-media-previous");
        let r = ui.add_enabled_ui(c.previous, |ui| {
            IconButton::new(Icon::SkipBack)
                .size(40.0)
                .tooltip(&prev)
                .show(ui)
        });
        if r.inner.clicked() {
            out.push(call(id, "media_previous_track", Vec::new(), None));
        }
        let pp = i18n.t("panel-media-play-pause");
        let r = ui.add_enabled_ui(c.play || c.pause, |ui| {
            IconButton::new(play_pause_icon(state))
                .primary()
                .size(52.0)
                .tooltip(&pp)
                .show(ui)
        });
        if r.inner.clicked() {
            out.push(play_pause(id, state));
        }
        let next = i18n.t("panel-media-next");
        let r = ui.add_enabled_ui(c.next, |ui| {
            IconButton::new(Icon::SkipForward)
                .size(40.0)
                .tooltip(&next)
                .show(ui)
        });
        if r.inner.clicked() {
            out.push(call(id, "media_next_track", Vec::new(), None));
        }
    });
}

/// The current source as a select field; a click opens the list in a popover.
fn source_select(
    ui: &mut egui::Ui,
    id: &EntityRef,
    state: &EntityState,
    sources: &[AttrValue],
    mem: &mut PanelMemory,
    out: &mut Vec<Command>,
) {
    use crate::ds::surfaces::Popover;
    use crate::ds::widgets::{MenuItem, Select};
    let current = text(state, "source").unwrap_or("–");
    let r = Select::new(current).open(mem.source_menu).show(ui);
    if r.clicked() {
        mem.source_menu = !mem.source_menu;
    }
    let mut pick = None;
    Popover::new(("media-source", id.id.as_str()), r.rect)
        .width(r.rect.width())
        .show(ui.ctx(), &mut mem.source_menu, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for s in sources {
                let AttrValue::Str(s) = s else { continue };
                if MenuItem::new(s)
                    .selected(&**s == current)
                    .show(ui)
                    .clicked()
                {
                    pick = Some(s.clone());
                }
            }
        });
    if let Some(s) = pick {
        mem.source_menu = false;
        if *s != *current {
            out.push(call(
                id,
                "select_source",
                vec![("source".into(), AttrValue::Str(s.clone()))],
                Some(OptimisticPatch {
                    state: None,
                    set_attrs: vec![("source".into(), AttrValue::Str(s))],
                }),
            ));
        }
    }
}

/// One chip per player that can join; a lit chip is in this player's group.
pub(crate) fn group_chips(
    ui: &mut egui::Ui,
    id: &EntityRef,
    state: &EntityState,
    candidates: &[(EntityRef, String)],
    out: &mut Vec<Command>,
) {
    let members = group_of(state);
    let is_member = |e: &EntityRef| {
        members
            .iter()
            .any(|m| matches!(m, AttrValue::Str(s) if **s == *e.id.as_str()))
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (e, name) in candidates {
            let on = is_member(e);
            if crate::ds::surfaces::Chip::new(name)
                .toggle(on)
                .show(ui)
                .clicked()
            {
                out.push(if on {
                    unjoin_command(e)
                } else {
                    join_command(id, std::slice::from_ref(e))
                });
            }
        }
    });
}
