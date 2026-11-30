//! The HydroNode station profile (P4.3.2, SPEC §16): an incident badge coloured by the
//! highest open severity, the air quality band as the widget's accent, and the analysis
//! with live events in the panel.

use floorlight_core::Replica;
use floorlight_house::StationBinding;
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr, attr_map};

use super::{Badge, ProfileCtx, Severity, WidgetProfile};
use crate::overlay::Importance;

pub struct HydroNode;

pub const EVENTS: [&str; 2] = ["hydronode_incident", "hydronode_analysis"];

/// SPEC §16 severities, ordered.
pub fn severity(s: &str) -> Severity {
    match s {
        "info" => Severity::Info,
        "warning" => Severity::Warning,
        "high" => Severity::High,
        "critical" => Severity::Critical,
        // `none` and anything unknown are neutral
        _ => Severity::None,
    }
}

/// The accent of an air quality band; unknown bands have none.
pub fn band_colour(band: &str) -> Option<egui::Color32> {
    Some(match band {
        "good" => egui::Color32::from_rgb(70, 190, 90), // style-ok: the AQI category colours
        "moderate" => egui::Color32::from_rgb(230, 210, 60), // style-ok: the AQI category colours
        "unhealthy_for_sensitive_groups" => egui::Color32::from_rgb(240, 140, 40), // style-ok: the AQI category colours
        "unhealthy" => egui::Color32::from_rgb(220, 50, 50), // style-ok: the AQI category colours
        "very_unhealthy" => egui::Color32::from_rgb(140, 60, 160), // style-ok: the AQI category colours
        "hazardous" => egui::Color32::from_rgb(120, 20, 35), // style-ok: the AQI category colours
        _ => return None,
    })
}

fn with_suffix<'a>(
    replica: &'a Replica,
    b: &StationBinding,
    suffix: &str,
) -> impl Iterator<Item = (EntityRef, &'a EntityState)> {
    let ids: Vec<EntityRef> = b
        .entities
        .iter()
        .filter(|e| e.0.ends_with(suffix))
        .map(|e| e.to_ref())
        .collect();
    ids.into_iter()
        .filter_map(move |id| replica.view(&id).map(|s| (id, s)))
}

fn text(v: &AttrValue) -> Option<&str> {
    match v {
        AttrValue::Str(s) => Some(s),
        _ => None,
    }
}

fn list_text(v: Option<&AttrValue>) -> Vec<String> {
    match v {
        Some(AttrValue::List(l)) => l.iter().filter_map(text).map(str::to_owned).collect(),
        Some(AttrValue::Str(s)) => vec![s.to_string()],
        _ => Vec::new(),
    }
}

/// The station id the events carry: `sensor.<station>_incidents_open` → `<station>`.
pub fn station_id(b: &StationBinding) -> Option<&str> {
    b.entities.iter().find_map(|e| {
        e.0.strip_suffix("_incidents_open")?
            .split_once('.')
            .map(|(_, s)| s)
    })
}

/// The incident badge: the open count and the highest severity.
pub fn badge(replica: &Replica, b: &StationBinding) -> Option<Badge> {
    let (_, s) = with_suffix(replica, b, "_incidents_open").next()?;
    let count = s
        .state
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())? as u32;
    let worst = match attr(&s.attributes, "incidents") {
        Some(AttrValue::List(list)) => list
            .iter()
            .filter_map(|i| attr_map(i, "severity").and_then(text))
            .map(severity)
            .max()
            .unwrap_or(Severity::None),
        _ => Severity::None,
    };
    Some(Badge {
        count,
        severity: worst,
    })
}

/// The accent: the band of the first air quality index.
pub fn accent(replica: &Replica, b: &StationBinding) -> Option<egui::Color32> {
    let (_, s) = with_suffix(replica, b, "_air_quality_index").next()?;
    match attr(&s.attributes, "band") {
        Some(AttrValue::Str(band)) => band_colour(band),
        _ => None,
    }
}

/// The panel's text, top to bottom: the newest live event for this station, each
/// analysis (summary, findings, recommendations, time) and the open incidents.
pub fn panel_lines(replica: &Replica, b: &StationBinding) -> Vec<String> {
    let mut out = Vec::new();
    let station = station_id(b);
    if let Some(e) = replica.events().find(|e| {
        EVENTS.contains(&&*e.event_type) && attr_map(&e.data, "stationId").and_then(text) == station
    }) {
        let summary = attr_map(&e.data, "summary").and_then(text).unwrap_or("");
        let sev = attr_map(&e.data, "severity").and_then(text).unwrap_or("");
        out.push(
            format!("Live {}: {sev} {summary}", e.event_type)
                .trim_end()
                .to_owned(),
        );
    }
    for (_, s) in with_suffix(replica, b, "_analysis") {
        let a = |k| attr(&s.attributes, k);
        if let Some(summary) = a("summary").and_then(text) {
            out.push(summary.to_owned());
        }
        out.extend(
            list_text(a("findings"))
                .into_iter()
                .map(|f| format!("• {f}")),
        );
        out.extend(
            list_text(a("recommendations"))
                .into_iter()
                .map(|r| format!("→ {r}")),
        );
        if let Some(t) = a("generated_at").and_then(text) {
            out.push(format!("({t})"));
        }
    }
    if let Some((_, s)) = with_suffix(replica, b, "_incidents_open").next()
        && let Some(AttrValue::List(list)) = attr(&s.attributes, "incidents")
    {
        for i in list {
            let f = |k| attr_map(i, k).and_then(text).unwrap_or("–");
            out.push(format!(
                "! {} · {} · {} · {}",
                f("sensor_name"),
                f("category"),
                f("severity"),
                f("since")
            ));
        }
    }
    out
}

impl WidgetProfile for HydroNode {
    fn id(&self) -> &'static str {
        "hydronode"
    }
    fn matches(&self, entities: &[EntityRef]) -> bool {
        entities
            .iter()
            .any(|e| e.id.as_str().ends_with("_incidents_open"))
    }
    fn accent(&self, replica: &Replica, b: &StationBinding) -> Option<egui::Color32> {
        accent(replica, b)
    }
    fn badge(&self, replica: &Replica, b: &StationBinding) -> Option<Badge> {
        badge(replica, b)
    }
    fn importance(&self, replica: &Replica, b: &StationBinding) -> Importance {
        if badge(replica, b).is_some_and(|x| x.count > 0 && x.severity >= Severity::Warning) {
            Importance::Important
        } else {
            Importance::Normal
        }
    }
    fn panel(&self, ui: &mut egui::Ui, ctx: &mut ProfileCtx<'_>) {
        let t = crate::ds::tokens(ui.ctx());
        let lines = panel_lines(ctx.replica, ctx.binding);
        if lines.is_empty() {
            return;
        }
        ui.label(crate::ds::text::small("HydroNode", &t).color(t.dim));
        ui.add_space(t.space[1]);
        for line in lines {
            // incidents start with "! " (see `panel_lines`)
            match line.strip_prefix("! ") {
                Some(rest) => {
                    ui.horizontal(|ui| {
                        crate::ds::icon::show(
                            ui,
                            crate::ds::icon::Icon::TriangleAlert,
                            13.0,
                            t.warn,
                        );
                        ui.label(crate::ds::text::small(rest, &t));
                    });
                }
                None => {
                    ui.label(crate::ds::text::small(line, &t).color(t.dim));
                }
            }
        }
    }
    fn events(&self) -> &'static [&'static str] {
        &EVENTS
    }
}
