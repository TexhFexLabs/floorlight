//! Media players (P4.2.1): the object glows while playing, a tap plays or pauses, and the
//! panel has artwork, title, artist and the controls the player supports.

use std::sync::Arc;

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{
    AttrValue, Attributes, Command, EntityRef, EntityState, OptimisticPatch, attr,
};

use super::{DeviceKind, PanelCtx, state_line};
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

fn call(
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

/// The volume slider (shared by the panel and the card).
pub fn volume_slider(
    ui: &mut egui::Ui,
    mem: &mut PanelMemory,
    id: &EntityRef,
    state: &EntityState,
    now_ms: u64,
    out: &mut Vec<Command>,
) {
    let cur = match attr(&state.attributes, "volume_level") {
        Some(AttrValue::Num(v)) if v.is_finite() => *v,
        _ => 0.0,
    };
    let mut v = mem.local_volume.unwrap_or(cur).clamp(0.0, 1.0);
    let r = ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false));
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

/// The d-pad, select, menu, home and play/pause.
fn remote_pad(ui: &mut egui::Ui, remote: &EntityRef, out: &mut Vec<Command>) {
    use crate::ds::icon::{Icon, button as icon_button};
    let size = egui::vec2(44.0, 40.0);
    // an icon, or a text label (`None` icon)
    let mut button = |ui: &mut egui::Ui, icon: Option<Icon>, label: &str, name: &str| {
        let r = match icon {
            Some(i) => icon_button(ui, i, size),
            None => ui.add(egui::Button::new(label).min_size(size)),
        };
        if r.clicked() {
            out.push(remote_command(remote, name));
        }
    };
    egui::Grid::new("remote-pad").show(ui, |ui| {
        ui.label("");
        button(ui, Some(Icon::ChevronUp), "", "up");
        ui.label("");
        ui.end_row();
        button(ui, Some(Icon::ChevronLeft), "", "left");
        button(ui, None, "OK", "select");
        button(ui, Some(Icon::ChevronRight), "", "right");
        ui.end_row();
        ui.label("");
        button(ui, Some(Icon::ChevronDown), "", "down");
        ui.label("");
        ui.end_row();
    });
    ui.horizontal(|ui| {
        button(ui, None, "Menu", "menu");
        button(ui, Some(Icon::House), "", "home");
        button(ui, Some(Icon::Play), "", "play_pause");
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
        let mut out = Vec::new();
        state_line(ui, ctx);
        let (id, state, now, i18n) = (ctx.id, ctx.state, ctx.now_ms, ctx.i18n);
        let c = media_controls(state);
        if let Some(tex) = ctx.artwork {
            ui.add(egui::Image::new((tex, egui::vec2(128.0, 128.0))));
        }
        if let Some(t) = text(state, "media_title") {
            ui.label(egui::RichText::new(t).strong());
        }
        if let Some(a) = text(state, "media_artist") {
            ui.label(a);
        }
        let mem = &mut *ctx.memory;
        ui.add_enabled_ui(ctx.enabled, |ui| {
            ui.horizontal(|ui| {
                let button = |ui: &mut egui::Ui, icon| {
                    crate::ds::icon::button(ui, icon, egui::vec2(48.0, 40.0)).clicked()
                };
                if c.previous && button(ui, crate::ds::icon::Icon::SkipBack) {
                    out.push(call(id, "media_previous_track", Vec::new(), None));
                }
                if (c.play || c.pause) && button(ui, play_pause_icon(state)) {
                    out.push(play_pause(id, state));
                }
                if c.next && button(ui, crate::ds::icon::Icon::SkipForward) {
                    out.push(call(id, "media_next_track", Vec::new(), None));
                }
            });
            if c.volume {
                ui.label(i18n.t("panel-volume"));
                volume_slider(ui, mem, id, state, now, &mut out);
            }
            if let Some(remote) = ctx
                .replica
                .and_then(|r| sibling_remote(r, id, ctx.object_remote))
            {
                ui.label(i18n.t("panel-remote"));
                remote_pad(ui, &remote, &mut out);
            }
            if let Some(replica) = ctx.replica
                && attr(&state.attributes, "group_members").is_some()
            {
                let candidates = group_candidates(replica, id);
                if !candidates.is_empty() {
                    ui.label(i18n.t("panel-group"));
                    let members = group_of(state);
                    let is_member = |e: &EntityRef| {
                        members
                            .iter()
                            .any(|m| matches!(m, AttrValue::Str(s) if **s == *e.id.as_str()))
                    };
                    for (e, name) in candidates {
                        let mut on = is_member(&e);
                        if ui.checkbox(&mut on, name).changed() {
                            out.push(if on {
                                join_command(id, std::slice::from_ref(&e))
                            } else {
                                unjoin_command(&e)
                            });
                        }
                    }
                }
            }
            if c.source
                && let Some(AttrValue::List(sources)) = attr(&state.attributes, "source_list")
            {
                let current = text(state, "source").unwrap_or("–");
                ui.label(i18n.t("panel-source"));
                egui::ComboBox::from_id_salt("media-source")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for s in sources {
                            let AttrValue::Str(s) = s else { continue };
                            if ui.selectable_label(&**s == current, &**s).clicked() {
                                out.push(call(
                                    id,
                                    "select_source",
                                    vec![("source".into(), AttrValue::Str(s.clone()))],
                                    Some(OptimisticPatch {
                                        state: None,
                                        set_attrs: vec![(
                                            "source".into(),
                                            AttrValue::Str(s.clone()),
                                        )],
                                    }),
                                ));
                            }
                        }
                    });
            }
        });
        out
    }
}
