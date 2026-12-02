//! The station widget (P4.3.1): the values the user picked, in order, current state only
//! (never forecast attributes); a profile may add a badge and an accent.

use std::sync::Arc;

use floorlight_core::Replica;
use floorlight_house::{ObjectId, StationBinding};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};
use glam::Vec3;

use super::format::{ValueKind, format_value, numeric, state_text};
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;
use crate::profiles::{ProfileRegistry, Severity};

pub const STATION_PRIORITY: u8 = 40;

fn name_of<'a>(id: &'a EntityRef, s: &'a EntityState) -> &'a str {
    match attr(&s.attributes, "friendly_name") {
        Some(AttrValue::Str(n)) => n,
        _ => id.id.as_str(),
    }
}

/// One line: `<name>: <value>` with the value formatted for its device class, or the
/// translated state text for non-numeric entities (a `weather.*` shows its condition,
/// nothing else; review M3).
pub fn station_line(out: &mut String, id: &EntityRef, s: &EntityState, i18n: &crate::I18n) {
    let kind = ValueKind::of_device_class(match attr(&s.attributes, "device_class") {
        Some(AttrValue::Str(c)) => Some(c),
        _ => None,
    });
    let mut value = String::new();
    if numeric(s).is_some() {
        format_value(&mut value, s, kind, i18n.lang());
    } else if matches!(&*s.state, "" | "unavailable" | "unknown") {
        value.push('–');
    } else {
        value.push_str(&state_text(s, i18n));
    }
    out.clear();
    out.push_str(name_of(id, s));
    out.push_str(": ");
    out.push_str(&value);
}

/// The widget's lines for `b` (tests and the panel).
pub fn station_lines(replica: &Replica, b: &StationBinding, i18n: &crate::I18n) -> Vec<String> {
    b.shown
        .iter()
        .map(|e| {
            let id = e.to_ref();
            let mut line = String::new();
            match replica.view(&id) {
                Some(s) => station_line(&mut line, &id, s, i18n),
                None => {
                    line.push_str(id.id.as_str());
                    line.push_str(": –");
                }
            }
            line
        })
        .collect()
}

/// The status colour of an incident severity (theme tokens).
pub fn severity_tone(s: Severity, t: &crate::ds::Tokens) -> egui::Color32 {
    match s {
        Severity::None => t.dim,
        Severity::Info => t.info,
        Severity::Warning => t.warn,
        Severity::High | Severity::Critical => t.alert,
    }
}

pub struct StationWidget {
    pub anchor: Vec3,
    pub floor: usize,
    pub object: ObjectId,
    pub binding: StationBinding,
    shown: Vec<EntityRef>,
    profiles: Arc<ProfileRegistry>,
}

impl StationWidget {
    pub fn new(
        anchor: Vec3,
        floor: usize,
        object: ObjectId,
        binding: StationBinding,
        profiles: Arc<ProfileRegistry>,
    ) -> Self {
        let shown = binding.shown.iter().map(|e| e.to_ref()).collect();
        Self {
            anchor,
            floor,
            object,
            binding,
            shown,
            profiles,
        }
    }
}

impl OverlayWidget for StationWidget {
    fn object(&self) -> Option<&ObjectId> {
        Some(&self.object)
    }
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        STATION_PRIORITY
    }
    fn importance(&self, replica: &Replica) -> Importance {
        self.profiles
            .resolve(&self.binding)
            .map_or(Importance::Normal, |p| p.importance(replica, &self.binding))
    }
    fn size_hint(&self) -> egui::Vec2 {
        super::callout::size(self.shown.len().max(1))
    }
    fn callout(&self) -> bool {
        true
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let profile = self.profiles.resolve(&self.binding);
        let accent = profile.and_then(|p| p.accent(ctx.replica, &self.binding));
        let badge = profile.and_then(|p| p.badge(ctx.replica, &self.binding));
        let t = crate::ds::tokens(ui.ctx());
        let mut lines: Vec<String> = Vec::with_capacity(self.shown.len());
        for id in &self.shown {
            let mut line = String::new();
            match ctx.replica.view(id) {
                Some(s) => station_line(&mut line, id, s, ctx.i18n),
                None => {
                    line.push_str(id.id.as_str());
                    line.push_str(": –");
                }
            }
            lines.push(line);
        }
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let warn = badge.filter(|b| b.count > 0);
        let mut name = ctx.i18n.t("station-panel-title").into_owned();
        if let Some(b) = warn {
            use std::fmt::Write;
            let _ = write!(name, " · {}", b.count);
        }
        let tone = warn.map(|b| severity_tone(b.severity, &t)).or(accent);
        let r = super::callout::show(
            ui,
            ("station", ctx.id.0),
            ctx.anchor,
            ctx.mirrored,
            &super::callout::Callout {
                icon: if warn.is_some() {
                    crate::ds::icon::Icon::TriangleAlert
                } else {
                    crate::ds::icon::Icon::Activity
                },
                tone: tone.unwrap_or(t.text),
                border: tone.map(super::callout::status_border),
                name: &name,
                lines: &refs,
            },
        );
        let body = r.body.union(r.disc);
        if body.clicked() {
            *ctx.open_panel = Some(self.object.clone());
        }
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.shown
    }
    fn class(&self) -> Class {
        Class::Numeric
    }
}

/// One current value of a `weather.*` entity (F5).
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherValue {
    /// `temperature`, `humidity`, `pressure` or `wind_speed` (also its Fluent key suffix).
    pub key: &'static str,
    pub value: String,
    pub unit: String,
    pub icon: crate::ds::icon::Icon,
}

/// The current values of a `weather.*` entity from its attributes, formatted like every
/// other value (F6); never the forecast.
pub fn weather_values(s: &EntityState, lang: &str) -> Vec<WeatherValue> {
    use crate::ds::icon::Icon;
    use crate::overlay::format::number;
    // (attribute, its unit attribute, fallback unit, decimals, trim zeros, icon)
    const KEYS: [(&str, &str, &str, usize, bool, Icon); 4] = [
        (
            "temperature",
            "temperature_unit",
            "°C",
            1,
            false,
            Icon::Thermometer,
        ),
        ("humidity", "", "%", 0, true, Icon::Droplets),
        ("pressure", "pressure_unit", "hPa", 2, true, Icon::Activity),
        ("wind_speed", "wind_speed_unit", "km/h", 1, true, Icon::Wind),
    ];
    KEYS.iter()
        .filter_map(|&(key, unit_key, fallback, decimals, trim, icon)| {
            let v = match attr(&s.attributes, key) {
                Some(AttrValue::Num(v)) if v.is_finite() => *v,
                _ => return None,
            };
            let unit = match attr(&s.attributes, unit_key) {
                Some(AttrValue::Str(u)) => u.to_string(),
                _ => fallback.to_owned(),
            };
            Some(WeatherValue {
                key,
                value: number(v, decimals, trim, lang),
                unit,
                icon,
            })
        })
        .collect()
}

/// The icon of a station value, from its device class.
fn value_icon(s: &EntityState) -> crate::ds::icon::Icon {
    use crate::ds::icon::Icon;
    match attr(&s.attributes, "device_class") {
        Some(AttrValue::Str(c)) => match &**c {
            "temperature" => Icon::Thermometer,
            "humidity" | "moisture" | "precipitation" => Icon::Droplets,
            "wind_speed"
            | "carbon_dioxide"
            | "pm25"
            | "pm10"
            | "aqi"
            | "volatile_organic_compounds" => Icon::Wind,
            "illuminance" | "irradiance" => Icon::Sun,
            "battery" => Icon::BatteryLow,
            _ => Icon::Activity,
        },
        _ => Icon::Activity,
    }
}

/// The station's panel content (P8.4.4, inside the panel frame): the profile's incident
/// pill, a KPI tile per bound value (two columns where they fit), then the profile's
/// details.
pub fn station_body(
    ui: &mut egui::Ui,
    i18n: &crate::I18n,
    replica: &Replica,
    b: &StationBinding,
    profiles: &ProfileRegistry,
) {
    let t = crate::ds::tokens(ui.ctx());
    let profile = profiles.resolve(b);
    if let Some(badge) = profile
        .and_then(|p| p.badge(replica, b))
        .filter(|x| x.count > 0)
    {
        let mut args = crate::FluentArgs::new();
        args.set("n", i64::from(badge.count));
        let word = i18n.t_args("station-incidents", Some(&args));
        crate::ds::surfaces::Pill::new(&word, severity_tone(badge.severity, &t)).show(ui);
        ui.add_space(t.space[2]);
    }
    let gap = t.space[2];
    let (cols, w) = crate::ds::layout::columns(ui.available_width(), 120.0, gap);
    let all: Vec<EntityRef> = if b.entities.is_empty() {
        b.shown.iter().map(|e| e.to_ref()).collect()
    } else {
        b.entities.iter().map(|e| e.to_ref()).collect()
    };
    // one tile per value; a weather entity adds its current values (F5)
    let mut tiles: Vec<(String, String, String, crate::ds::icon::Icon)> = Vec::new();
    for id in &all {
        match replica.view(id) {
            Some(s) => {
                let mut line = String::new();
                station_line(&mut line, id, s, i18n);
                let v = line.split_once(": ").map_or("–", |(_, v)| v).to_owned();
                let (n, u) = crate::info_card::split_unit(&v);
                tiles.push((name_of(id, s).to_owned(), n, u, value_icon(s)));
                if id.domain() == "weather" {
                    for w in weather_values(s, i18n.lang()) {
                        let label = i18n.t(&format!("station-weather-{}", w.key)).into_owned();
                        tiles.push((label, w.value, w.unit, w.icon));
                    }
                }
            }
            None => tiles.push((
                id.id.as_str().to_owned(),
                "–".to_owned(),
                String::new(),
                crate::ds::icon::Icon::Activity,
            )),
        }
    }
    for row in tiles.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, unit, icon) in row {
                let icon = *icon;
                ui.allocate_ui_with_layout(
                    egui::vec2(w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(w);
                        crate::ds::data::KpiTile::new(label, icon, value, unit).show(ui);
                    },
                );
            }
        });
        ui.add_space(gap);
    }
    if let Some(p) = profile {
        ui.add_space(t.space[2]);
        p.panel(
            ui,
            &mut crate::profiles::ProfileCtx {
                replica,
                binding: b,
                i18n,
            },
        );
    }
}
