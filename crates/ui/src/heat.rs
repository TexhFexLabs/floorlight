//! The heatmap's state, its mini scale in the title block and the hovered room's outline
//! (P4.1.4, P8.9.5).

use floorlight_core::{EntityKey, Replica};
use floorlight_house::House;
use floorlight_protocol::EntityRef;
use floorlight_render::heat::{HeatField, HeatValue};

use crate::I18n;
use crate::app::redraw::{Class, RedrawPolicy, Vis};

/// The heatmap's field and the room sensors that fill it.
#[derive(Default)]
pub struct HeatState {
    value: Option<HeatValue>,
    field: Option<HeatField>,
    /// (floor, room index, sensor) for the current value.
    rooms: Vec<(usize, usize, EntityRef)>,
    /// Per entry of `rooms`: whether it is an outdoor area (not on the legend, F1).
    outdoor: Vec<bool>,
    /// (floor, room index, value normalised to the scale) of every room with a value, for
    /// the mini scale (D32).
    values: Vec<(usize, usize, f32)>,
    upload: bool,
}

impl HeatState {
    /// What it shows now.
    pub fn value(&self) -> Option<HeatValue> {
        self.value
    }

    /// Shows `value` for `house` (or nothing): rebuilds the field from the replica's
    /// current values and binds the sensors (visible while on).
    pub fn configure(
        &mut self,
        house: &House,
        value: Option<HeatValue>,
        replica: &Replica,
        policy: &mut RedrawPolicy,
    ) {
        self.value = value;
        self.rooms.clear();
        self.outdoor.clear();
        policy.clear_bound(Vis::HEAT);
        self.upload = true;
        let Some(value) = value else {
            self.field = None;
            self.values.clear();
            return;
        };
        // explicit room sensors and sensor objects inside rooms (P5.F.3)
        for c in crate::climate::effective_climate(house, replica) {
            if let Some(id) = c.for_heat(value) {
                policy.bind(id, Vis::HEAT, Class::Numeric);
                policy.set_visible(id, Vis::HEAT, true);
                self.rooms.push((c.floor, c.room, id.clone()));
                let outdoor = house
                    .floors
                    .get(c.floor)
                    .and_then(|f| f.rooms.get(c.room))
                    .is_some_and(|r| r.outdoor);
                self.outdoor.push(outdoor);
            }
        }
        let mut field = HeatField::for_house(house);
        for (fi, ri, id) in &self.rooms {
            let f = &house.floors[*fi];
            field.set_room(
                *fi,
                &f.rooms[*ri],
                &f.nodes,
                room_value(replica, id),
                value.scale(),
            );
        }
        self.field = Some(field);
        self.refresh_values(replica);
    }

    /// Recomputes [`HeatState::values`] from the replica. Outdoor areas are left out: the
    /// field still covers them, but the legend compares the rooms of the house (F1).
    fn refresh_values(&mut self, replica: &Replica) {
        self.values.clear();
        let Some(value) = self.value else { return };
        let (lo, hi) = value.scale();
        for (k, (fi, ri, id)) in self.rooms.iter().enumerate() {
            if self.outdoor.get(k).copied().unwrap_or(false) {
                continue;
            }
            if let Some(v) = room_value(replica, id) {
                self.values
                    .push((*fi, *ri, ((v - lo) / (hi - lo)).clamp(0.0, 1.0)));
            }
        }
    }

    /// `(floor, room, value 0..=1)` of every room with a value (the mini scale's dots).
    pub fn values(&self) -> &[(usize, usize, f32)] {
        &self.values
    }

    /// Updates the rooms whose sensor is among `dirty` (call before the frame applies
    /// them). Never per frame: only when a bound value changed.
    pub fn apply_changes(&mut self, house: &House, replica: &Replica, dirty: &[EntityKey]) {
        let (Some(value), Some(field)) = (self.value, self.field.as_mut()) else {
            return;
        };
        for (fi, ri, id) in &self.rooms {
            let hit = replica.key_of(id).is_some_and(|k| dirty.contains(&k));
            if hit && let Some(f) = house.floors.get(*fi) {
                field.set_room(
                    *fi,
                    &f.rooms[*ri],
                    &f.nodes,
                    room_value(replica, id),
                    value.scale(),
                );
                self.upload = true;
            }
        }
        if self.upload {
            self.refresh_values(replica);
        }
    }

    /// How many indoor rooms feed the current value (0: the legend explains why it is
    /// empty; outdoor areas do not count, F1).
    pub fn sources(&self) -> usize {
        self.outdoor.iter().filter(|o| !**o).count()
    }

    /// Whether the renderer needs [`HeatState::field_mut`] uploaded; clears the flag.
    pub fn take_upload(&mut self) -> bool {
        std::mem::take(&mut self.upload)
    }

    /// The field, `None` while off.
    pub fn field_mut(&mut self) -> Option<&mut HeatField> {
        self.field.as_mut()
    }
}

fn room_value(replica: &Replica, id: &EntityRef) -> Option<f32> {
    replica
        .view(id)
        .and_then(crate::overlay::format::numeric)
        .map(|v| v as f32)
}

/// The menu entries: off, then the three values.
const CHOICES: [(Option<HeatValue>, &str); 4] = [
    (None, "heat-off"),
    (Some(HeatValue::Temperature), "heat-temperature"),
    (Some(HeatValue::Humidity), "heat-humidity"),
    (Some(HeatValue::Co2), "heat-co2"),
];

/// The "Heatmap" menu in the viewer toolbar. Returns the new choice when it changed.
pub fn heat_menu(
    ui: &mut egui::Ui,
    i18n: &I18n,
    current: Option<HeatValue>,
) -> Option<Option<HeatValue>> {
    let mut choice = None;
    ui.menu_button(i18n.t("heat-title"), |ui| {
        for (v, key) in CHOICES {
            if ui.radio(current == v, i18n.t(key)).clicked() {
                if v != current {
                    choice = Some(v);
                }
                ui.close();
            }
        }
    });
    choice
}

fn unit(value: HeatValue) -> &'static str {
    match value {
        HeatValue::Temperature => "°C",
        HeatValue::Humidity => "%",
        HeatValue::Co2 => "ppm",
    }
}

/// The legend's min, mid and max labels, e.g. `16 °C`, `22 °C`, `28 °C`.
pub fn legend_labels(value: HeatValue, lang: &str) -> [String; 3] {
    let (lo, hi) = value.scale();
    let fmt = |v: f32| {
        // the scales are whole numbers except a possible .5 middle
        let s = crate::overlay::format::number(f64::from(v), 1, true, lang);
        format!("{s} {}", unit(value))
    };
    [fmt(lo), fmt((lo + hi) / 2.0), fmt(hi)]
}

/// The mini scale's ramp width and height, logical px (U27).
pub const SCALE_W: f32 = 120.0;
pub const SCALE_H: f32 = 4.0;
/// A room dot's radius on the scale.
pub const DOT_R: f32 = 3.5;

/// What the mini scale shows.
pub struct MiniScale<'a> {
    pub value: HeatValue,
    /// `(floor, room, value 0..=1)`.
    pub rooms: &'a [(usize, usize, f32)],
    /// Rooms that feed the value (0: a hint says why the scale is empty).
    pub sources: usize,
}

/// The heatmap's mini scale (U27, D32): the value's name, mono min and max, a 4 px ramp
/// and one dot per room with a value. Fills `dots` with each dot's rect and sets `hovered`
/// to the room under the pointer.
pub fn mini_scale(
    ui: &mut egui::Ui,
    i18n: &I18n,
    s: &MiniScale<'_>,
    dots: &mut Vec<((usize, usize), egui::Rect)>,
    hovered: &mut Option<(usize, usize)>,
) {
    use crate::ds::text::{Weight, font};
    let t = crate::ds::tokens(ui.ctx());
    dots.clear();
    *hovered = None;
    let key = CHOICES
        .iter()
        .find(|(v, _)| *v == Some(s.value))
        .map_or("heat-title", |(_, k)| k);
    let mono = |txt: &str| {
        egui::RichText::new(txt)
            .font(font(Weight::Mono, 11.0))
            .color(t.dim)
    };
    if s.sources == 0 {
        // nothing to show: say why and how to fix it (P5.F.3), under the value's name (a
        // wrapped hint next to it ran across the name, F1)
        let hint = match s.value {
            HeatValue::Temperature => "heat-no-sources-temperature",
            HeatValue::Humidity => "heat-no-sources-humidity",
            HeatValue::Co2 => "heat-no-sources-co2",
        };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(crate::ds::text::eyebrow(&i18n.t(key), &t));
            ui.set_max_width(360.0);
            ui.add(egui::Label::new(crate::ds::text::small(i18n.t(hint).as_ref(), &t)).wrap());
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(crate::ds::text::eyebrow(&i18n.t(key), &t));
        let labels = legend_labels(s.value, i18n.lang());
        ui.label(mono(&labels[0]));
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(SCALE_W, 2.0 * DOT_R + 4.0), egui::Sense::hover());
        let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(SCALE_W, SCALE_H));
        let p = ui.painter();
        let n = 24;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let r = egui::Rect::from_min_max(
                egui::pos2(bar.left() + bar.width() * t0, bar.top()),
                egui::pos2(
                    bar.left() + bar.width() * (i + 1) as f32 / n as f32,
                    bar.bottom(),
                ),
            );
            p.rect_filled(r, 0.0, ramp(t0 + 0.5 / n as f32));
        }
        let pointer = resp.hover_pos();
        for &(f, r, v) in s.rooms {
            let c = egui::pos2(bar.left() + bar.width() * v, bar.center().y);
            let dot = egui::Rect::from_center_size(c, egui::vec2(2.0 * DOT_R, 2.0 * DOT_R));
            dots.push(((f, r), dot));
            if pointer.is_some_and(|q| q.distance(c) <= DOT_R + 3.0) && hovered.is_none() {
                *hovered = Some((f, r));
            }
            let hot = *hovered == Some((f, r));
            p.circle(
                c,
                if hot { DOT_R + 1.0 } else { DOT_R },
                ramp(v),
                egui::Stroke::new(1.5, if hot { t.text } else { t.bg }),
            );
        }
        ui.label(mono(&labels[2]));
    });
}

/// Outlines room `room` of floor `floor` in the accent on the background layer, lifted
/// by `lift` (the hovered dot of the mini scale, D32).
#[allow(clippy::too_many_arguments)]
pub fn paint_room_outline(
    ctx: &egui::Context,
    house: &House,
    floor: usize,
    room: usize,
    lift: f32,
    view_proj: glam::Mat4,
    tokens: &crate::ds::Tokens,
    clip: egui::Rect,
) {
    let Some(f) = house.floors.get(floor) else {
        return;
    };
    let Some(r) = f.rooms.get(room) else { return };
    let vp = ctx.content_rect().size();
    let vp = glam::Vec2::new(vp.x, vp.y);
    let z = f.elevation + lift + 0.02;
    let pts: Option<Vec<egui::Pos2>> = r
        .boundary
        .iter()
        .map(|n| {
            let &(x, y) = f.nodes.get(n)?;
            crate::app::state::project(view_proj, glam::Vec3::new(x, y, z), vp)
                .map(|s| egui::pos2(s.x, s.y))
        })
        .collect();
    let Some(pts) = pts.filter(|p| p.len() >= 3) else {
        return;
    };
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::unique("heat-room-outline"),
    ))
    .with_clip_rect(clip)
    .add(egui::Shape::closed_line(
        pts,
        egui::Stroke::new(2.0, tokens.accent),
    ));
}

/// The shader's ramp (blue → cyan → green → yellow → red), for the legend.
pub fn ramp(t: f32) -> egui::Color32 {
    const STOPS: [[f32; 3]; 5] = [
        [0.15, 0.30, 0.95],
        [0.10, 0.80, 0.90],
        [0.20, 0.80, 0.30],
        [0.95, 0.85, 0.20],
        [0.95, 0.25, 0.15],
    ];
    let x = t.clamp(0.0, 1.0) * 4.0;
    let i = (x.floor() as usize).min(3);
    let f = x - i as f32;
    let c: [u8; 3] = std::array::from_fn(|k| {
        ((STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f) * 255.0).round() as u8
    });
    egui::Color32::from_rgb(c[0], c[1], c[2]) // style-ok: the heatmap colour scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_uses_the_locale() {
        assert_eq!(
            legend_labels(HeatValue::Temperature, "de"),
            ["16 °C", "22 °C", "28 °C"]
        );
        assert_eq!(
            legend_labels(HeatValue::Co2, "en"),
            ["400 ppm", "1000 ppm", "1600 ppm"]
        );
        assert_eq!(legend_labels(HeatValue::Humidity, "de")[1], "50 %");
    }

    #[test]
    fn state_binds_the_chosen_sensors_and_tracks_changes() {
        use floorlight_house::{Entity, RoomClimate};
        use floorlight_protocol::{EntityState, ServerMsg, SourceId};
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        house.floors[0].rooms[0].climate = Some(RoomClimate {
            temperature: Some(Entity("sensor.t".into())),
            ..Default::default()
        });
        let t = EntityRef::new(SourceId(0), "sensor.t");
        let mut replica = Replica::new();
        let snap = |v: &str| ServerMsg::Snapshot {
            entities: vec![(
                t.clone(),
                EntityState {
                    state: v.into(),
                    attributes: vec![],
                    last_changed: 0.0,
                    last_updated: 0.0,
                },
            )],
        };
        replica.apply(&snap("17"), 0);
        let mut policy = RedrawPolicy::new();
        let mut h = HeatState::default();
        h.configure(&house, Some(HeatValue::Humidity), &replica, &mut policy);
        assert!(!policy.is_bound(&t), "no humidity sensor");
        h.configure(&house, Some(HeatValue::Temperature), &replica, &mut policy);
        assert!(policy.is_visible(&t));
        assert!(h.take_upload());
        let covered = |h: &mut HeatState| {
            *h.field_mut()
                .unwrap()
                .layer(0)
                .iter()
                .find(|x| x[1] == 255)
                .unwrap()
        };
        assert_eq!(covered(&mut h)[0], 21); // (17 - 16) / 12
        replica.apply(&snap("28"), 0);
        let mut dirty = Vec::new();
        replica.drain_dirty(&mut dirty);
        h.apply_changes(&house, &replica, &dirty);
        assert!(h.take_upload());
        assert_eq!(covered(&mut h)[0], 255);
        h.apply_changes(&house, &replica, &[]);
        assert!(!h.take_upload(), "nothing changed, nothing uploaded");
        h.configure(&house, None, &replica, &mut policy);
        assert!(!policy.is_bound(&t));
        assert!(h.field_mut().is_none());
    }

    #[test]
    fn ramp_ends_are_blue_and_red() {
        let lo = ramp(0.0);
        let hi = ramp(1.0);
        assert!(lo.b() > lo.r() && hi.r() > hi.b());
    }
    /// P9.3 (O2): an outdoor room with a sensor feeds the heatmap's field like a room; it
    /// is not a legend source (F1).
    #[test]
    fn outdoor_rooms_feed_the_heatmap() {
        use floorlight_house::{Entity, RoomClimate};
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let r = &mut house.floors[0].rooms[0];
        r.outdoor = true;
        r.climate = Some(RoomClimate {
            temperature: Some(Entity("sensor.t".into())),
            ..Default::default()
        });
        let mut policy = RedrawPolicy::new();
        let mut h = HeatState::default();
        h.configure(
            &house,
            Some(HeatValue::Temperature),
            &Replica::new(),
            &mut policy,
        );
        assert_eq!(h.rooms.len(), 1, "the field covers it");
        assert_eq!(h.sources(), 0, "not on the legend");
    }
}
