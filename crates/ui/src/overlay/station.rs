//! The station widget (P4.3.1): the values the user picked, in order, current state only
//! (never forecast attributes); a profile may add a badge and an accent.

use std::sync::Arc;

use floorlight_core::Replica;
use floorlight_house::{ObjectId, StationBinding};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};
use glam::Vec3;

use super::format::{ValueKind, format_value, numeric};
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
/// state text for non-numeric entities (a `weather.*` shows its condition, nothing else).
pub fn station_line(out: &mut String, id: &EntityRef, s: &EntityState, lang: &str) {
    let kind = ValueKind::of_device_class(match attr(&s.attributes, "device_class") {
        Some(AttrValue::Str(c)) => Some(c),
        _ => None,
    });
    let mut value = String::new();
    if numeric(s).is_some() {
        format_value(&mut value, s, kind, lang);
    } else if matches!(&*s.state, "" | "unavailable" | "unknown") {
        value.push('–');
    } else {
        value.push_str(&s.state);
    }
    out.clear();
    out.push_str(name_of(id, s));
    out.push_str(": ");
    out.push_str(&value);
}

/// The widget's lines for `b` (tests and the panel).
pub fn station_lines(replica: &Replica, b: &StationBinding, lang: &str) -> Vec<String> {
    b.shown
        .iter()
        .map(|e| {
            let id = e.to_ref();
            let mut line = String::new();
            match replica.view(&id) {
                Some(s) => station_line(&mut line, &id, s, lang),
                None => {
                    line.push_str(id.id.as_str());
                    line.push_str(": –");
                }
            }
            line
        })
        .collect()
}

fn severity_colour(s: Severity) -> egui::Color32 {
    match s {
        Severity::None => egui::Color32::from_gray(140), // style-ok: the incident severity scale
        Severity::Info => egui::Color32::from_rgb(70, 140, 230), // style-ok: the incident severity scale
        Severity::Warning => egui::Color32::from_rgb(230, 180, 40), // style-ok: the incident severity scale
        Severity::High => egui::Color32::from_rgb(240, 120, 30), // style-ok: the incident severity scale
        Severity::Critical => egui::Color32::from_rgb(220, 40, 40), // style-ok: the incident severity scale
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
                Some(s) => station_line(&mut line, id, s, ctx.i18n.lang()),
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
        let tone = warn.map(|b| severity_colour(b.severity)).or(accent);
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

/// The station's panel: every bound entity with its value, then the profile's content.
/// Returns `true` when the user closed it.
pub fn station_panel(
    ctx: &egui::Context,
    i18n: &crate::I18n,
    replica: &Replica,
    b: &StationBinding,
    profiles: &ProfileRegistry,
) -> bool {
    let mut close = false;
    let all = StationBinding {
        shown: b.entities.clone(),
        ..b.clone()
    };
    egui::Window::new(i18n.t("station-panel-title"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 48.0))
        .show(ctx, |ui| {
            for line in station_lines(replica, &all, i18n.lang()) {
                ui.label(line);
            }
            if let Some(p) = profiles.resolve(b) {
                ui.separator();
                p.panel(
                    ui,
                    &mut crate::profiles::ProfileCtx {
                        replica,
                        binding: b,
                        i18n,
                    },
                );
            }
            close = ui.button(i18n.t("panel-close")).clicked();
        });
    close
}
