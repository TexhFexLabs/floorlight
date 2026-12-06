//! The quick access pill (P8.11.2, ADR 0047, plan decision D36): 1–10 chips to the right of
//! the media pill. Toggle chips (switch, light, input_boolean, fan) switch optimistically,
//! run chips (scene, script, button) flash for 300 ms, mode chips (select, input_select)
//! open a popover with the options. The hub's list reaches every role; a device may hide
//! the pill or keep its own list.

use std::sync::Arc;

use floorlight_core::Replica;
use floorlight_protocol::msg::{QUICK_DOMAINS, QUICK_MAX};
use floorlight_protocol::{AttrValue, Command, EntityRef, OptimisticPatch, attr};

/// This device's choice (Settings → This device → Bottom bars).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum QuickChoice {
    /// The hub's list.
    #[default]
    Hub,
    /// No quick pill.
    Hidden,
    /// The device's own list.
    List(Vec<EntityRef>),
}

impl QuickChoice {
    /// The stored spelling: `hub`, `hidden` or a comma-separated list of entity ids
    /// (`<source>:<id>` outside source 0, review M1).
    pub fn to_text(&self) -> String {
        match self {
            QuickChoice::Hub => "hub".into(),
            QuickChoice::Hidden => "hidden".into(),
            QuickChoice::List(l) => l
                .iter()
                .map(|e| e.to_stored())
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// The inverse of [`QuickChoice::to_text`]; unknown domains are dropped, the list is
    /// cut to ten.
    pub fn parse(text: &str) -> Self {
        match text.trim() {
            "" | "hub" => QuickChoice::Hub,
            "hidden" => QuickChoice::Hidden,
            list => QuickChoice::List(
                list.split(',')
                    .filter_map(floorlight_protocol::EntityRef::from_stored)
                    .filter(|e| QUICK_DOMAINS.contains(&e.domain()))
                    .take(QUICK_MAX)
                    .collect(),
            ),
        }
    }
}

/// The entries to show: the location room's switchable entities first (P10.6.1), then
/// the device's own list or the hub's; none when the pill is hidden. Never an entry of a
/// domain the pill cannot show, never one twice and never more than ten.
pub fn resolve<'a>(
    choice: &'a QuickChoice,
    hub: &'a [EntityRef],
    room_first: &'a [EntityRef],
    hidden: &crate::hidden::Hidden,
) -> Vec<&'a EntityRef> {
    let list: &[EntityRef] = match choice {
        QuickChoice::Hub => hub,
        QuickChoice::Hidden => return Vec::new(),
        QuickChoice::List(l) => l,
    };
    let mut out: Vec<&EntityRef> = Vec::with_capacity(QUICK_MAX);
    for e in room_first.iter().chain(list) {
        if out.len() == QUICK_MAX {
            break;
        }
        if QUICK_DOMAINS.contains(&e.domain()) && !out.contains(&e) && !hidden.entity(e) {
            out.push(e);
        }
    }
    out
}

/// The entities of the objects inside room `room_id` (any floor), in the floor's object
/// order: the location room's chips (P10.6.1). Empty for a room the house does not have.
pub fn room_entities(house: &floorlight_house::House, room_id: &str) -> Vec<EntityRef> {
    let Some(f) = house
        .floors
        .iter()
        .find(|f| f.rooms.iter().any(|r| r.id.as_str() == room_id))
    else {
        return Vec::new();
    };
    f.objects
        .iter()
        .filter(|o| {
            floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
                .is_some_and(|r| r.id.as_str() == room_id)
        })
        .filter_map(|o| o.entity.as_ref().map(floorlight_house::Entity::to_ref))
        .collect()
}

/// What a chip does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKind {
    Toggle,
    Run,
    Mode,
}

pub fn kind(id: &EntityRef) -> Option<ChipKind> {
    match id.domain() {
        "switch" | "light" | "input_boolean" | "fan" => Some(ChipKind::Toggle),
        "scene" | "script" | "button" => Some(ChipKind::Run),
        "select" | "input_select" => Some(ChipKind::Mode),
        _ => None,
    }
}

/// Runs a scene or script (`turn_on`) or presses a button (`press`).
pub fn run_command(id: &EntityRef) -> Command {
    let service = if id.domain() == "button" {
        "press"
    } else {
        "turn_on"
    };
    Command::CallService {
        domain: id.domain().into(),
        service: service.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: None,
    }
}

/// Picks `option` of a select (`select_option`), optimistically.
pub fn select_command(id: &EntityRef, option: &str) -> Command {
    Command::CallService {
        domain: id.domain().into(),
        service: "select_option".into(),
        target: id.clone(),
        data: vec![("option".into(), AttrValue::Str(option.into()))],
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(option)),
            set_attrs: Vec::new(),
        }),
    }
}

/// The chip's name: the friendly name, at most 14 characters, then an ellipsis.
pub fn chip_name(replica: &Replica, id: &EntityRef) -> String {
    let name = replica
        .view(id)
        .and_then(|s| match attr(&s.attributes, "friendly_name") {
            Some(AttrValue::Str(n)) if !n.is_empty() => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_else(|| id.id.as_str().to_owned());
    if name.chars().count() > 14 {
        let cut: String = name.chars().take(13).collect();
        format!("{cut}…")
    } else {
        name
    }
}

/// The pill's state across frames.
#[derive(Clone, Debug, Default)]
pub struct QuickBar {
    pub choice: QuickChoice,
    /// The location room's entities, shown first (P10.6.1); set when the house or the
    /// location room changes, never per frame.
    pub room_first: Vec<EntityRef>,
    /// Floors and rooms this device hides: their entities get no chip (P10.6.3).
    pub area: crate::hidden::Hidden,
    /// A run chip flashes until this time (ms).
    pub flash: Option<(EntityRef, u64)>,
    /// The mode chip whose popover is open.
    pub open: Option<EntityRef>,
    pub rect: Option<egui::Rect>,
}

/// The chips' widths: icon, gap, text, chevron for modes, padding.
fn chip_widths(ctx: &egui::Context, entries: &[EntityRef], replica: &Replica) -> Vec<f32> {
    let t = crate::ds::tokens(ctx);
    let font = egui::FontId::proportional(t.size.small);
    entries
        .iter()
        .map(|e| {
            let mode = kind(e) == Some(ChipKind::Mode);
            let mut label = chip_name(replica, e);
            if mode && let Some(s) = replica.view(e) {
                label = format!("{label} · {}", s.state);
            }
            let w = ctx.fonts_mut(|f| f.layout_no_wrap(label, font.clone(), t.text).size().x);
            12.0 + 14.0 + 6.0 + w + if mode { 16.0 } else { 0.0 } + 12.0
        })
        .collect()
}

/// The pill's width for chips of `widths` within `max`: all of them when they fit, else
/// only as many as fit whole, so no chip is cut at the pill's edge (the rest scroll in).
/// At least the first chip.
pub fn fit_width(widths: &[f32], max: f32) -> f32 {
    const GAP: f32 = 6.0;
    const PAD: f32 = 20.0;
    let mut w = PAD;
    for (i, cw) in widths.iter().enumerate() {
        let next = w + cw + if i > 0 { GAP } else { 0.0 };
        if next > max && i > 0 {
            break;
        }
        w = next;
    }
    w
}

/// The width the pill wants this frame (`None`: no pill), so the media pill can make room.
pub fn wanted_width(ctx: &egui::Context, bar: &QuickBar, replica: &Replica) -> Option<f32> {
    let entries: Vec<EntityRef> = resolve(&bar.choice, replica.quick(), &bar.room_first, &bar.area)
        .into_iter()
        .cloned()
        .collect();
    if entries.is_empty() {
        return None;
    }
    let widths = chip_widths(ctx, &entries, replica);
    Some(widths.iter().sum::<f32>() + 6.0 * (widths.len() as f32 - 1.0) + 20.0)
}

/// What the shell passes to [`show`].
pub struct QuickCtx<'a> {
    pub replica: &'a Replica,
    pub free: egui::Rect,
    /// The media pill's rect this frame: the quick pill sits to its right.
    pub media: Option<egui::Rect>,
    pub now_ms: u64,
    /// Commands may go out (`AppState::can_command`): a viewer sees the chips disabled
    /// (review M6).
    pub commands: bool,
}

fn icon_of(id: &EntityRef) -> crate::ds::icon::Icon {
    use crate::ds::icon::Icon;
    match id.domain() {
        "light" => Icon::Lightbulb,
        "fan" => Icon::Fan,
        "switch" | "input_boolean" => Icon::Power,
        "scene" | "script" => Icon::Play,
        "button" => Icon::CircleCheck,
        _ => Icon::List,
    }
}

/// Paints the pill and returns the commands its chips issued.
#[allow(clippy::too_many_lines)]
pub fn show(ctx: &egui::Context, bar: &mut QuickBar, c: QuickCtx<'_>) -> Vec<Command> {
    let mut out = Vec::new();
    let entries: Vec<EntityRef> =
        resolve(&bar.choice, c.replica.quick(), &bar.room_first, &bar.area)
            .into_iter()
            .cloned()
            .collect();
    // 1.1.1: a phone has room for one bar at the bottom; the media pill wins
    let phone = crate::ds::layout::Breakpoint::of(ctx.content_rect().size())
        == crate::ds::layout::Breakpoint::Phone;
    if entries.is_empty() || (phone && c.media.is_some()) {
        bar.rect = None;
        bar.open = None;
        return out;
    }
    if bar
        .flash
        .as_ref()
        .is_some_and(|(_, until)| *until <= c.now_ms)
    {
        bar.flash = None;
    }
    let t = crate::ds::tokens(ctx);
    let h = t.touch(52.0);
    let chip_h = t.touch(30.0);
    let font = egui::FontId::proportional(t.size.small);
    let widths = chip_widths(ctx, &entries, c.replica);
    let content = widths.iter().sum::<f32>() + 6.0 * (widths.len() as f32 - 1.0) + 20.0;
    // to the right of the media pill, else centred; never over the floor stack
    let right_edge = c.free.max.x - 96.0;
    let (x0, max_w) = match c.media {
        Some(m) => (m.max.x + 12.0, right_edge - (m.max.x + 12.0)),
        None => {
            let w = content.min(c.free.width() - 32.0 - 96.0);
            (c.free.center().x - w / 2.0, w)
        }
    };
    if max_w < 120.0 {
        // no room beside the media pill (Compact, Phone): above it
        bar.rect = None;
    }
    let w = fit_width(&widths, max_w.max(120.0)).min(content);
    let y = match (c.media, max_w < 120.0) {
        (Some(m), true) => m.min.y - 8.0 - h,
        _ => c.free.max.y - 16.0 - h,
    };
    let x = if max_w < 120.0 {
        c.free.center().x - w / 2.0
    } else {
        x0
    };
    let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    bar.rect = Some(rect);
    let mut open_anchor = None;
    egui::Area::new(egui::Id::unique("quick-pill"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            crate::ds::surfaces::paint_glass(ui, rect, h / 2.0, true);
            let inner = rect.shrink2(egui::vec2(10.0, (h - chip_h) / 2.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            if !c.commands {
                ui.disable();
                ui.multiply_opacity(0.5);
            }
            egui::ScrollArea::horizontal()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (e, w) in entries.iter().zip(&widths) {
                            let state = c.replica.view(e);
                            let unavailable = state.is_none_or(|s| &*s.state == "unavailable");
                            let k = kind(e).unwrap_or(ChipKind::Run);
                            let on =
                                k == ChipKind::Toggle && state.is_some_and(|s| &*s.state == "on");
                            let flash = bar.flash.as_ref().is_some_and(|(f, _)| f == e);
                            let sense = if unavailable || !c.commands {
                                egui::Sense::hover()
                            } else {
                                egui::Sense::click()
                            };
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(*w, chip_h), sense);
                            let lit = on || flash;
                            let (fill, fg) = if lit {
                                (t.accent, t.on_accent)
                            } else {
                                (t.card, t.text)
                            };
                            let alpha = if unavailable { 0.4 } else { 1.0 };
                            let p = ui.painter();
                            p.rect_filled(r, chip_h / 2.0, fill.gamma_multiply(alpha));
                            if !lit {
                                p.rect_stroke(
                                    r,
                                    chip_h / 2.0,
                                    egui::Stroke::new(1.0, t.line2.gamma_multiply(alpha)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let icon_r = egui::Rect::from_center_size(
                                egui::pos2(r.min.x + 12.0 + 7.0, r.center().y),
                                egui::Vec2::splat(14.0),
                            );
                            crate::ds::icon::paint(
                                p,
                                icon_of(e),
                                icon_r,
                                fg.gamma_multiply(alpha),
                                1.6,
                            );
                            let mut label = chip_name(c.replica, e);
                            if k == ChipKind::Mode
                                && let Some(s) = state
                            {
                                label = format!("{label} · {}", s.state);
                            }
                            p.text(
                                egui::pos2(icon_r.max.x + 6.0, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                font.clone(),
                                fg.gamma_multiply(alpha),
                            );
                            if k == ChipKind::Mode {
                                crate::ds::icon::paint(
                                    p,
                                    crate::ds::icon::Icon::ChevronDown,
                                    egui::Rect::from_center_size(
                                        egui::pos2(r.max.x - 14.0, r.center().y),
                                        egui::Vec2::splat(12.0),
                                    ),
                                    t.dim,
                                    1.6,
                                );
                            }
                            if bar.open.as_ref() == Some(e) {
                                open_anchor = Some(r);
                            }
                            if resp.clicked() {
                                match k {
                                    ChipKind::Toggle => {
                                        if let Some(cmd) =
                                            floorlight_core::replica::toggle(c.replica, e)
                                        {
                                            out.push(cmd);
                                        }
                                    }
                                    ChipKind::Run => {
                                        out.push(run_command(e));
                                        bar.flash = Some((e.clone(), c.now_ms + 300));
                                        ctx.request_repaint_after(
                                            std::time::Duration::from_millis(300),
                                        );
                                    }
                                    ChipKind::Mode => {
                                        bar.open = if bar.open.as_ref() == Some(e) {
                                            None
                                        } else {
                                            Some(e.clone())
                                        };
                                    }
                                }
                            }
                        }
                    });
                });
        });
    // the mode chip's options
    if let (Some(id), Some(anchor)) = (bar.open.clone(), open_anchor) {
        let mut open = true;
        let current = c
            .replica
            .view(&id)
            .map(|s| s.state.to_string())
            .unwrap_or_default();
        let options: Vec<String> = c
            .replica
            .view(&id)
            .and_then(|s| match attr(&s.attributes, "options") {
                Some(AttrValue::List(l)) => Some(
                    l.iter()
                        .filter_map(|v| match v {
                            AttrValue::Str(s) => Some(s.to_string()),
                            _ => None,
                        })
                        .collect(),
                ),
                _ => None,
            })
            .unwrap_or_default();
        crate::ds::surfaces::Popover::new(("quick-mode", id.id.as_str()), anchor)
            .width(200.0)
            .show(ctx, &mut open, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for o in &options {
                    if crate::ds::widgets::MenuItem::new(o)
                        .selected(*o == current)
                        .show(ui)
                        .clicked()
                    {
                        if *o != current {
                            out.push(select_command(&id, o));
                        }
                        bar.open = None;
                    }
                }
            });
        if !open {
            bar.open = None;
        }
    }
    out
}

/// Every entity the pill can show, with its name, sorted by name (the list editors).
pub fn candidates(replica: &Replica) -> Vec<(EntityRef, String)> {
    let mut v: Vec<(EntityRef, String)> = replica
        .entities()
        .filter(|(e, _)| QUICK_DOMAINS.contains(&e.domain()))
        .map(|(e, _)| (e.clone(), chip_name(replica, e)))
        .collect();
    v.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| a.0.id.as_str().cmp(b.0.id.as_str()))
    });
    v
}

/// Edits a quick access list: one row per entry with a remove button, then "Add …" with
/// the entities not in the list yet (at most ten). Returns whether the list changed.
pub fn list_editor(
    ui: &mut egui::Ui,
    salt: &str,
    list: &mut Vec<EntityRef>,
    candidates: &[(EntityRef, String)],
    i18n: &crate::I18n,
) -> bool {
    use crate::ds::icon::Icon;
    use crate::ds::widgets::IconButton;
    let t = crate::ds::tokens(ui.ctx());
    let mut changed = false;
    let mut remove = None;
    for (i, e) in list.iter().enumerate() {
        let name = candidates
            .iter()
            .find(|(c, _)| c == e)
            .map_or(e.id.as_str(), |(_, n)| n.as_str());
        ui.horizontal(|ui| {
            crate::ds::icon::show(ui, icon_of(e), 14.0, t.dim);
            ui.label(crate::ds::text::body(name, &t));
            ui.label(crate::ds::text::small(e.id.as_str(), &t).color(t.faint));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let rm = i18n.t("quick-remove");
                if IconButton::new(Icon::X)
                    .size(24.0)
                    .tooltip(&rm)
                    .show(ui)
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        list.remove(i);
        changed = true;
    }
    if list.len() < QUICK_MAX {
        let free: Vec<&(EntityRef, String)> = candidates
            .iter()
            .filter(|(c, _)| !list.contains(c))
            .collect();
        if !free.is_empty() {
            let names: Vec<String> = free
                .iter()
                .map(|(e, n)| format!("{n} ({})", e.id.as_str()))
                .collect();
            let open_id = egui::Id::unique("quick-add-open").with(salt);
            let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
            let add = i18n.t("quick-add").into_owned();
            if let Some(i) = crate::panels::settings::select_menu(
                ui,
                &format!("quick-add-{salt}"),
                &add,
                &names,
                &mut open,
            ) {
                list.push(free[i].0.clone());
                changed = true;
            }
            ui.data_mut(|d| d.insert_temp(open_id, open));
        }
    } else {
        ui.label(crate::ds::text::small(i18n.t("quick-full"), &t).color(t.dim));
    }
    changed
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{EntityState, ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    #[test]
    fn quick_device_override_hidden_and_list() {
        let hub = vec![r("light.a"), r("scene.b")];
        assert_eq!(
            resolve(&QuickChoice::Hub, &hub, &[], &Default::default()),
            [&hub[0], &hub[1]]
        );
        assert!(resolve(&QuickChoice::Hidden, &hub, &[], &Default::default()).is_empty());
        let own = QuickChoice::List(vec![r("switch.c")]);
        assert_eq!(
            resolve(&own, &hub, &[], &Default::default()),
            [&r("switch.c")]
        );
        // stored spellings
        for c in [QuickChoice::Hub, QuickChoice::Hidden, own] {
            assert_eq!(QuickChoice::parse(&c.to_text()), c);
        }
        assert_eq!(
            QuickChoice::parse("sensor.x,light.y"),
            QuickChoice::List(vec![r("light.y")]),
            "an unsupported domain is dropped"
        );
        // a hub list from an older build with too many entries is cut
        let many: Vec<EntityRef> = (0..12).map(|i| r(&format!("switch.s{i}"))).collect();
        assert_eq!(
            resolve(&QuickChoice::Hub, &many, &[], &Default::default()).len(),
            QUICK_MAX
        );
    }

    /// P10.6.1: the location room's switchable entities come first, then the list,
    /// without duplicates and within the limit.
    #[test]
    fn quick_lists_room_entities_first() {
        let hub = vec![r("light.a"), r("scene.b")];
        let room = vec![r("sensor.t"), r("light.desk"), r("light.a")];
        assert_eq!(
            resolve(&QuickChoice::Hub, &hub, &room, &Default::default()),
            [&r("light.desk"), &r("light.a"), &r("scene.b")]
        );
        assert!(
            resolve(&QuickChoice::Hidden, &hub, &room, &Default::default()).is_empty(),
            "a hidden pill stays hidden"
        );
        let many: Vec<EntityRef> = (0..12).map(|i| r(&format!("switch.s{i}"))).collect();
        assert_eq!(
            resolve(&QuickChoice::Hub, &hub, &many, &Default::default()).len(),
            QUICK_MAX
        );
    }

    #[test]
    fn room_entities_are_the_objects_inside_the_room() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        assert_eq!(room_entities(&house, "r1"), [r("light.demo")]);
        assert!(room_entities(&house, "gone").is_empty());
    }

    #[test]
    fn chip_kinds_and_commands() {
        assert_eq!(kind(&r("fan.x")), Some(ChipKind::Toggle));
        assert_eq!(kind(&r("script.x")), Some(ChipKind::Run));
        assert_eq!(kind(&r("input_select.x")), Some(ChipKind::Mode));
        assert_eq!(kind(&r("sensor.x")), None);
        let Command::CallService { service, .. } = run_command(&r("button.door"));
        assert_eq!(&*service, "press");
        let Command::CallService { service, .. } = run_command(&r("scene.movie"));
        assert_eq!(&*service, "turn_on");
    }

    #[test]
    fn select_chip_sets_option() {
        let Command::CallService {
            domain,
            service,
            data,
            optimistic,
            ..
        } = select_command(&r("input_select.mode"), "Away");
        assert_eq!((&*domain, &*service), ("input_select", "select_option"));
        assert_eq!(data, vec![("option".into(), AttrValue::Str("Away".into()))]);
        assert_eq!(optimistic.and_then(|o| o.state).as_deref(), Some("Away"));
    }

    /// 1.1.1: on a phone only one bar fits at the bottom: while the media pill shows, the
    /// quick pill stays hidden; without media it shows.
    #[test]
    fn phone_shows_quick_pill_only_without_media() {
        let mut rep = Replica::new();
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![(
                    r("light.a"),
                    EntityState {
                        state: "off".into(),
                        attributes: vec![],
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                )],
            },
            0,
        );
        rep.apply(&ServerMsg::QuickList(vec![r("light.a")]), 0);
        let ctx = egui::Context::default();
        let screen = egui::vec2(390.0, 844.0);
        let run = |bar: &mut QuickBar, media: Option<egui::Rect>| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                show(
                    ui.ctx(),
                    bar,
                    QuickCtx {
                        replica: &rep,
                        free: egui::Rect::from_min_size(egui::Pos2::ZERO, screen),
                        media,
                        now_ms: 0,
                        commands: true,
                    },
                );
            });
            out.textures_delta.clear();
        };
        let mut bar = QuickBar::default();
        run(&mut bar, None);
        assert!(bar.rect.is_some(), "no media: the quick pill shows");
        let pill = egui::Rect::from_min_size(egui::pos2(12.0, 780.0), egui::vec2(366.0, 52.0));
        run(&mut bar, Some(pill));
        assert!(bar.rect.is_none(), "media on a phone: no quick pill");
    }

    /// Owner screenshot (P8.14.1): a chip is never cut at the pill's edge.
    #[test]
    fn pill_ends_after_the_last_whole_chip() {
        let widths = [100.0, 120.0, 140.0];
        // everything fits: padding 20 + chips + 2 gaps
        assert_eq!(fit_width(&widths, 1000.0), 20.0 + 360.0 + 12.0);
        // the third chip would be cut: the pill ends after the second
        assert_eq!(fit_width(&widths, 300.0), 20.0 + 100.0 + 6.0 + 120.0);
        // never less than the first chip
        assert_eq!(fit_width(&widths, 50.0), 120.0);
    }

    #[test]
    fn chip_name_is_cut_after_14() {
        let mut rep = Replica::new();
        let st = |n: &str| EntityState {
            state: "on".into(),
            attributes: vec![("friendly_name".into(), AttrValue::Str(n.into()))],
            last_changed: 0.0,
            last_updated: 0.0,
        };
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![
                    (r("light.a"), st("Küche")),
                    (r("light.b"), st("Wohnzimmer Stehlampe")),
                ],
            },
            0,
        );
        assert_eq!(chip_name(&rep, &r("light.a")), "Küche");
        assert_eq!(chip_name(&rep, &r("light.b")), "Wohnzimmer St…");
        assert_eq!(chip_name(&rep, &r("light.none")), "light.none");
    }
}
