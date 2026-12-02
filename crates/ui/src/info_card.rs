//! The floating info card (P8.4.4, design spec §5.2): a glass card at the top right of the
//! 3D stage, left of the tool column, opened by a server, media or door callout. It shows
//! a title with a status dot and pill, a sub line, a big value with its label, the change
//! over the last hour and a sparkline, the source and the age, and the actions "Open
//! dashboard" (servers) or "Details" (media) and "Hide".
//!
//! [`card_model`] is pure (tests); [`show`] paints it.

use floorlight_core::Replica;
use floorlight_house::{House, ObjectId};
use floorlight_protocol::EntityRef;
use floorlight_protocol::dash::{Metric, Tile};

use crate::I18n;
use crate::dashboard::tiles::{TileLevel, format_tile_value, tile_label, tile_level};
use crate::overlay::server::{ServerStatus, summarize};

/// What the card is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfoTarget {
    /// A server dashboard, by server id.
    Server(Box<str>),
    /// A media player object.
    Media(ObjectId),
    /// A door or window contact, by its entity.
    Contact(EntityRef),
}

/// The status colour of the card's dot and pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Ok,
    Warn,
    Alert,
}

impl Tone {
    pub fn color(self, t: &crate::ds::Tokens) -> egui::Color32 {
        match self {
            Self::Neutral => t.dim,
            Self::Ok => t.ok,
            Self::Warn => t.warn,
            Self::Alert => t.alert,
        }
    }
}

/// The card's main action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardAction {
    OpenDashboard(Box<str>),
    OpenPanel(ObjectId),
}

/// Everything the card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardModel {
    pub title: String,
    pub sub: String,
    pub tone: Option<Tone>,
    /// The pill's word ("Warning").
    pub pill: Option<String>,
    /// The big number and its unit ("71", "°C").
    pub value: Option<(String, String)>,
    /// Under the number ("CPU temperature"), or the media title.
    pub label: String,
    /// "+6 °C in 1 h", or the artist.
    pub detail: Option<String>,
    pub spark: Vec<f32>,
    /// The source ("Home Assistant").
    pub source: String,
    /// "3 min ago".
    pub age: Option<String>,
    pub action: Option<CardAction>,
}

/// Splits a formatted value at its unit: `"71 °C"` → `("71", "°C")`, `"37 %"` → `("37",
/// "%")`, a value without a unit stays whole.
pub fn split_unit(v: &str) -> (String, String) {
    match v.rsplit_once(' ') {
        Some((n, u)) if !u.is_empty() && !u.starts_with(|c: char| c.is_ascii_digit()) => {
            (n.to_owned(), u.to_owned())
        }
        _ => (v.to_owned(), String::new()),
    }
}

/// The last `n` one-minute averages of `e` (oldest first).
fn recent(replica: &Replica, e: &EntityRef, n: usize) -> Vec<f32> {
    let h = replica.history();
    h.series(e)
        .map(|sid| {
            let (_, it) = h.buckets(sid);
            let v: Vec<f32> = it.map(|b| b.avg).filter(|v| v.is_finite()).collect();
            let from = v.len().saturating_sub(n);
            v[from..].to_vec()
        })
        .unwrap_or_default()
}

/// The tile the card features: the worst one above normal, else temperature, CPU, RAM,
/// disk, load (in that order).
fn featured<'a>(tiles: &'a [Tile], replica: &Replica) -> Option<&'a Tile> {
    const ORDER: [Metric; 5] = [
        Metric::Temperature,
        Metric::CpuPercent,
        Metric::RamPercent,
        Metric::Disk,
        Metric::Load,
    ];
    let rank = |t: &Tile| ORDER.iter().position(|m| *m == t.metric);
    let candidates = || tiles.iter().filter(|t| rank(t).is_some());
    candidates()
        .filter(|t| tile_level(t, replica) != TileLevel::Normal)
        .max_by_key(|t| (tile_level(t, replica), std::cmp::Reverse(rank(t))))
        .or_else(|| candidates().min_by_key(|t| rank(t)))
}

fn room_of(house: &House, fi: usize, x: f32, y: f32) -> Option<&str> {
    let f = house.floors.get(fi)?;
    floorlight_house::rooms::room_at(f, glam::Vec2::new(x, y)).map(|r| r.name.as_str())
}

fn source_name(i18n: &I18n, e: &EntityRef) -> String {
    if e.source.0 == 0 {
        "Home Assistant".to_owned()
    } else {
        i18n.t("card-source-data").into_owned()
    }
}

/// The card for `target`, or `None` when it no longer exists.
pub fn card_model(
    target: &InfoTarget,
    replica: &Replica,
    house: &House,
    i18n: &I18n,
    unix_ms: u64,
) -> Option<CardModel> {
    match target {
        InfoTarget::Server(id) => server_card(id, replica, house, i18n, unix_ms),
        InfoTarget::Media(object) => media_card(object, replica, house, i18n, unix_ms),
        InfoTarget::Contact(e) => contact_card(e, replica, house, i18n, unix_ms),
    }
}

fn server_card(
    id: &str,
    replica: &Replica,
    house: &House,
    i18n: &I18n,
    unix_ms: u64,
) -> Option<CardModel> {
    let srv = replica.dashboards()?.server(id)?;
    let sum = summarize(srv, replica);
    let (tone, pill) = match sum.status {
        ServerStatus::Ok => (Tone::Ok, "card-status-ok"),
        ServerStatus::Warn => (Tone::Warn, "card-status-warn"),
        ServerStatus::Crit => (Tone::Alert, "card-status-crit"),
        ServerStatus::Offline => (Tone::Neutral, "card-status-offline"),
    };
    let room = house.floors.iter().enumerate().find_map(|(fi, f)| {
        f.objects
            .iter()
            .find(|o| o.server.as_deref() == Some(id))
            .and_then(|o| room_of(house, fi, o.pos.0, o.pos.1))
    });
    let mut card = CardModel {
        title: srv.name.to_string(),
        sub: room.unwrap_or_default().to_owned(),
        tone: Some(tone),
        pill: Some(i18n.t(pill).into_owned()),
        action: Some(CardAction::OpenDashboard(srv.id.clone())),
        ..Default::default()
    };
    if let Some(tile) = featured(&srv.tiles, replica) {
        let mut v = String::new();
        format_tile_value(&mut v, tile, replica, i18n.lang(), None);
        let (n, unit) = split_unit(&v);
        // big numbers from 10 up without decimals, as the mockup ("71 °C")
        let n = match n.replace(',', ".").parse::<f64>() {
            Ok(x) if x.abs() >= 10.0 => format!("{x:.0}"),
            _ => n,
        };
        card.value = Some((n, unit.clone()));
        card.label = tile_label(tile, i18n).into_owned();
        if let Some(e) = tile.entities.first() {
            card.spark = recent(replica, e, 60);
            if card.spark.len() >= 2 {
                let d = card.spark[card.spark.len() - 1] - card.spark[0];
                let mut args = crate::FluentArgs::new();
                let unit = if unit == "%" {
                    " %".to_owned()
                } else {
                    format!(" {unit}")
                };
                args.set("delta", format!("{d:+.0}{}", unit.trim_end()));
                card.detail = Some(i18n.t_args("card-delta-hour", Some(&args)).into_owned());
            }
            card.source = source_name(i18n, e);
            card.age = replica
                .view(e)
                .and_then(|s| crate::panel::changed_ago(i18n, s.last_updated, unix_ms));
        }
    }
    Some(card)
}

fn media_card(
    object: &ObjectId,
    replica: &Replica,
    house: &House,
    i18n: &I18n,
    unix_ms: u64,
) -> Option<CardModel> {
    let (fi, o) = house
        .floors
        .iter()
        .enumerate()
        .find_map(|(fi, f)| f.objects.iter().find(|o| &o.id == object).map(|o| (fi, o)))?;
    let e = o.entity.as_ref()?.to_ref();
    let s = replica.view(&e)?;
    let tone = match &*s.state {
        "playing" => Tone::Ok,
        "unavailable" => Tone::Alert,
        _ => Tone::Neutral,
    };
    let key = format!("panel-state-{}", s.state);
    let word = i18n.t(&key);
    let pill = if word.starts_with("panel-state-") {
        s.state.to_string()
    } else {
        word.into_owned()
    };
    let text = |k| crate::devices::media::text(s, k).map(str::to_owned);
    Some(CardModel {
        title: crate::panel::display_name(&e, s).to_owned(),
        sub: room_of(house, fi, o.pos.0, o.pos.1)
            .unwrap_or_default()
            .to_owned(),
        tone: Some(tone),
        pill: Some(pill),
        value: None,
        label: text("media_title").unwrap_or_default(),
        detail: text("media_artist").or_else(|| text("app_name")),
        spark: Vec::new(),
        source: source_name(i18n, &e),
        age: crate::panel::changed_ago(i18n, s.last_changed, unix_ms),
        action: Some(CardAction::OpenPanel(object.clone())),
    })
}

fn contact_card(
    e: &EntityRef,
    replica: &Replica,
    house: &House,
    i18n: &I18n,
    unix_ms: u64,
) -> Option<CardModel> {
    let s = replica.view(e)?;
    let opening = house.floors.iter().find_map(|f| {
        f.walls
            .iter()
            .flat_map(|w| &w.openings)
            .find(|o| o.contact.as_ref().is_some_and(|c| c.to_ref() == *e))
    });
    let door = opening.is_none_or(|o| o.kind == floorlight_house::OpeningKind::Door);
    let open = &*s.state == "on";
    let tone = match (open, door) {
        (false, _) => Tone::Ok,
        (true, true) => Tone::Alert,
        (true, false) => Tone::Warn,
    };
    let mut card = CardModel {
        title: crate::panel::display_name(e, s).to_owned(),
        sub: i18n
            .t(if door {
                "card-kind-door"
            } else {
                "card-kind-window"
            })
            .into_owned(),
        tone: Some(tone),
        pill: Some(
            i18n.t(if open {
                "panel-state-open"
            } else {
                "panel-state-closed"
            })
            .into_owned(),
        ),
        source: source_name(i18n, e),
        age: crate::panel::changed_ago(i18n, s.last_changed, unix_ms),
        ..Default::default()
    };
    if open && s.last_changed.is_finite() && s.last_changed > 0.0 {
        let mins = ((unix_ms as f64 / 1000.0 - s.last_changed) / 60.0).max(0.0);
        card.value = Some((format!("{}", mins.floor() as i64), "min".to_owned()));
        card.label = i18n.t("card-open-for").into_owned();
    }
    Some(card)
}

/// What the user did with the card this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardOut {
    pub close: bool,
    pub action: Option<CardAction>,
    /// Where the card was painted.
    pub rect: Option<egui::Rect>,
}

/// The card's width (the mockup's 300 less ~7 %).
pub const CARD_W: f32 = 284.0;

/// Paints `card` with its top-right corner at `top_right`.
pub fn show(ctx: &egui::Context, top_right: egui::Pos2, card: &CardModel, i18n: &I18n) -> CardOut {
    use crate::ds::text;
    use crate::ds::widgets::{Button, ButtonKind, ButtonSize, IconButton};
    let t = crate::ds::tokens(ctx);
    let id = egui::Id::unique("info-card");
    let h_id = id.with("height");
    let height: f32 = ctx.data(|d| d.get_temp(h_id)).unwrap_or(220.0);
    let rect = egui::Rect::from_min_size(
        egui::pos2(top_right.x - CARD_W, top_right.y),
        egui::vec2(CARD_W, height),
    );
    let mut out = CardOut {
        rect: Some(rect),
        ..Default::default()
    };
    egui::Area::new(id)
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .fade_in(false)
        .show(ctx, |ui| {
            // the card fades in when it opens (160 ms)
            let k = crate::ds::motion::enter(ctx, id.with("enter"), crate::ds::motion::Anim::Std);
            ui.multiply_opacity(k.clamp(0.0, 1.0));
            crate::ds::surfaces::paint_glass(ui, rect, t.radius.section, true);
            // the glass takes the pointer: no orbit through the card
            ui.interact(rect, id.with("body"), egui::Sense::click());
            let inner = egui::Rect::from_min_max(
                rect.min + egui::vec2(16.0, 14.0),
                egui::pos2(rect.max.x - 14.0, rect.max.y + 400.0),
            );
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            ui.spacing_mut().item_spacing.y = 4.0;
            // title row: dot, title, pill, close
            ui.horizontal(|ui| {
                if let Some(tone) = card.tone {
                    crate::ds::surfaces::StatusDot::new(tone.color(&t))
                        .size(7.0)
                        .show(ui);
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&card.title)
                            .font(text::font(text::Weight::Medium, t.size.title))
                            .color(t.text),
                    )
                    .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = IconButton::new(crate::ds::icon::Icon::X)
                        .size(28.0)
                        .tooltip(&i18n.t("panel-close"))
                        .show(ui);
                    out.close |= close.clicked();
                    if let (Some(p), Some(tone)) = (&card.pill, card.tone) {
                        crate::ds::surfaces::Pill::new(p, tone.color(&t)).show(ui);
                    }
                });
            });
            if !card.sub.is_empty() {
                ui.label(text::small(&card.sub, &t).color(t.dim));
            }
            ui.add_space(6.0);
            let y = ui.cursor().min.y;
            ui.painter()
                .hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, t.line));
            ui.add_space(10.0);
            if let Some((n, unit)) = &card.value {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(text::display(n, &t, false));
                    if !unit.is_empty() {
                        ui.label(text::small(unit, &t).color(t.dim));
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if !card.label.is_empty() {
                        ui.add(egui::Label::new(text::small(&card.label, &t)).truncate());
                    }
                    if let Some(d) = &card.detail {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(d)
                                    .font(text::font(text::Weight::Medium, t.size.small))
                                    .color(t.text),
                            )
                            .truncate(),
                        );
                    }
                });
                if card.spark.len() >= 2 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let c = card.tone.map_or(t.dim, |tone| match tone {
                            Tone::Ok | Tone::Neutral => t.dim,
                            other => other.color(&t),
                        });
                        crate::ds::data::Sparkline::new(&card.spark)
                            .color(c)
                            .size(120.0, 26.0)
                            .show(ui);
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if !card.source.is_empty() {
                    ui.label(text::mono(&card.source, &t).color(t.faint));
                }
                if let Some(a) = &card.age {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(text::small(a, &t).color(t.faint));
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if let Some(a) = &card.action {
                    let label = i18n.t(match a {
                        CardAction::OpenDashboard(_) => "card-open-dashboard",
                        CardAction::OpenPanel(_) => "card-details",
                    });
                    if Button::new(&label)
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::S)
                        .show(ui)
                        .clicked()
                    {
                        out.action = Some(a.clone());
                    }
                }
                let hide = i18n.t("card-hide");
                if Button::new(&hide)
                    .kind(ButtonKind::Ghost)
                    .size(ButtonSize::S)
                    .show(ui)
                    .clicked()
                {
                    out.close = true;
                }
            });
            // the measured height for the next frame's glass
            let used = ui.min_rect().max.y - rect.min.y + 14.0;
            if (used - height).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(h_id, used));
                ctx.request_repaint();
            }
        });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_unit_cases() {
        assert_eq!(split_unit("71 °C"), ("71".into(), "°C".into()));
        assert_eq!(split_unit("37 %"), ("37".into(), "%".into()));
        assert_eq!(split_unit("0.42"), ("0.42".into(), String::new()));
        assert_eq!(split_unit("–"), ("–".into(), String::new()));
    }
}
