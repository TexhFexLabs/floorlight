//! The notifications UI (P8.5.2, ADR 0043): the bell's count, its popover list, the 3D
//! title line ("2 notices, 1 warning") and the local "Hide".
//!
//! The alerts come from the core host through the replica; this module only reads them.
//! Hiding is per device and lasts while the alert's key exists: a new episode (the door
//! opened again, a higher severity) has a new key and shows again.

use floorlight_core::Replica;
use floorlight_protocol::{Alert, AlertRule, AlertSeverity};

use crate::I18n;

/// What a click on an alert asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlertAction {
    /// Fly to the house object (or door/window opening) with this id.
    Object(Box<str>),
    /// Open this server's dashboard page.
    Dashboard(Box<str>),
}

/// Which alerts this device shows (P10.6.4): badge, list, title line and the callouts'
/// warning tint follow it. Announcements are separate (P10.6.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertShow {
    #[default]
    All,
    /// Warnings and critical alerts only.
    WarningUp,
    None,
}

impl AlertShow {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::WarningUp => "warning",
            Self::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "all" => Some(Self::All),
            "warning" => Some(Self::WarningUp),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    /// An alert of severity `s` is shown.
    pub fn shows(self, s: AlertSeverity) -> bool {
        match self {
            Self::All => true,
            Self::WarningUp => s >= AlertSeverity::Warning,
            Self::None => false,
        }
    }
}

/// The bell's state on this device.
#[derive(Clone, Debug, Default)]
pub struct AlertsUi {
    /// The list is open.
    pub open: bool,
    /// Keys hidden on this device.
    hidden: Vec<Box<str>>,
    /// Floors and rooms this device hides: their alerts are not shown (P10.6.3).
    pub area: crate::hidden::Hidden,
    /// Which severities this device shows (P10.6.4).
    pub show: AlertShow,
}

impl AlertsUi {
    /// Hides `key` on this device until it disappears from the list.
    pub fn hide(&mut self, key: &str) {
        if !self.hidden.iter().any(|k| &**k == key) {
            self.hidden.push(key.into());
        }
    }

    /// Forgets hidden keys that are no longer in `alerts` (so a later episode with the
    /// same key shows again).
    pub fn prune(&mut self, alerts: &[Alert]) {
        self.hidden.retain(|k| alerts.iter().any(|a| a.key == *k));
    }

    pub fn is_hidden(&self, key: &str) -> bool {
        self.hidden.iter().any(|k| &**k == key)
    }

    /// The alerts not hidden on this device, most severe first.
    pub fn visible<'a>(&'a self, alerts: &'a [Alert]) -> impl Iterator<Item = &'a Alert> + 'a {
        alerts.iter().filter(|a| {
            self.show.shows(a.severity) && !self.is_hidden(&a.key) && !self.area.entity(&a.entity)
        })
    }
}

/// The bell's badge: the visible warnings and criticals, or every visible alert when there
/// are none (ADR 0043).
pub fn badge_count(alerts: &[Alert], ui: &AlertsUi) -> usize {
    let warnings = ui
        .visible(alerts)
        .filter(|a| a.severity >= AlertSeverity::Warning)
        .count();
    if warnings > 0 {
        warnings
    } else {
        ui.visible(alerts).count()
    }
}

/// `(visible alerts, of which warnings or worse)` for the title line.
pub fn counts(alerts: &[Alert], ui: &AlertsUi) -> (usize, usize) {
    let all = ui.visible(alerts).count();
    let warn = ui
        .visible(alerts)
        .filter(|a| a.severity >= AlertSeverity::Warning)
        .count();
    (all, warn)
}

/// The status colour of a severity.
pub fn severity_color(s: AlertSeverity, t: &crate::ds::Tokens) -> egui::Color32 {
    match s {
        AlertSeverity::Notice => t.info,
        AlertSeverity::Warning => t.warn,
        AlertSeverity::Critical => t.alert,
    }
}

/// The colour of the worst visible alert, if any.
pub fn worst_color(
    alerts: &[Alert],
    ui: &AlertsUi,
    t: &crate::ds::Tokens,
) -> Option<egui::Color32> {
    ui.visible(alerts)
        .map(|a| a.severity)
        .max()
        .map(|s| severity_color(s, t))
}

fn minutes_since(since_ms: u64, unix_ms: u64) -> i64 {
    (unix_ms.saturating_sub(since_ms) / 60_000) as i64
}

/// The row's title ("Front door open for 12 min") and sub line ("Notice · 14:32").
pub fn alert_text(a: &Alert, replica: &Replica, i18n: &I18n, unix_ms: u64) -> (String, String) {
    let name = replica
        .view(&a.entity)
        .map_or(a.entity.id.as_str(), |s| {
            crate::panel::display_name(&a.entity, s)
        })
        .to_owned();
    let mut args = crate::FluentArgs::new();
    args.set("name", name.clone());
    args.set("n", minutes_since(a.since_ms, unix_ms));
    let key = match a.rule {
        AlertRule::Open => "alert-open",
        AlertRule::Unavailable => "alert-unavailable",
        AlertRule::Battery => {
            args.set("v", format!("{:.0}", a.value.unwrap_or(0.0)));
            "alert-battery"
        }
        AlertRule::Threshold => {
            let srv = a
                .server
                .as_deref()
                .and_then(|id| replica.dashboards()?.server(id));
            let server = srv.map_or_else(
                || a.server.as_deref().unwrap_or("").to_owned(),
                |s| s.name.to_string(),
            );
            args.set("server", server);
            // the tile the entity feeds: its label instead of the entity's long name
            let tile = srv.and_then(|s| {
                s.tiles.iter().find(|t| {
                    t.entities.first() == Some(&a.entity) || t.entities.contains(&a.entity)
                })
            });
            if tile.is_some_and(|t| t.metric == floorlight_protocol::dash::Metric::Services) {
                "alert-service-down"
            } else {
                if let Some(t) = tile {
                    args.set(
                        "name",
                        crate::dashboard::tiles::tile_label(t, i18n).into_owned(),
                    );
                }
                let value = replica.view(&a.entity).map_or_else(
                    || a.value.map(|v| format!("{v:.0}")).unwrap_or_default(),
                    |s| {
                        let mut out = String::new();
                        crate::overlay::format::format_value(
                            &mut out,
                            s,
                            crate::overlay::format::kind_of(s),
                            i18n.lang(),
                        );
                        out
                    },
                );
                args.set("value", value);
                "alert-threshold"
            }
        }
    };
    let title = i18n.t_args(key, Some(&args)).into_owned();
    let sev = i18n.t(match a.severity {
        AlertSeverity::Notice => "alert-sev-notice",
        AlertSeverity::Warning => "alert-sev-warning",
        AlertSeverity::Critical => "alert-sev-critical",
    });
    let ago = crate::panel::changed_ago(i18n, a.since_ms as f64 / 1000.0, unix_ms);
    let sub = match ago {
        Some(ago) => format!("{sev} · {ago}"),
        None => sev.into_owned(),
    };
    (title, sub)
}

/// What a click on `a` does: the dashboard for a threshold, else its object.
pub fn action_of(a: &Alert) -> Option<AlertAction> {
    match (a.rule, &a.server, &a.object) {
        (AlertRule::Threshold, Some(s), _) => Some(AlertAction::Dashboard(s.clone())),
        (_, _, Some(o)) => Some(AlertAction::Object(o.clone())),
        (_, Some(s), None) => Some(AlertAction::Dashboard(s.clone())),
        _ => None,
    }
}

/// The list under the bell. Returns the action of a clicked row; "Hide" hides locally.
pub fn show(
    ui_state: &mut AlertsUi,
    ctx: &egui::Context,
    anchor: egui::Rect,
    replica: &Replica,
    i18n: &I18n,
    unix_ms: u64,
) -> Option<AlertAction> {
    use crate::ds::text;
    use crate::ds::widgets::IconButton;
    let t = crate::ds::tokens(ctx);
    let alerts = replica.alerts();
    let mut action = None;
    let mut hide = None;
    let mut open = ui_state.open;
    let screen = ctx.content_rect();
    let width = 340.0_f32.min(screen.width() - 16.0);
    let anchor_left =
        egui::Rect::from_min_max(egui::pos2(anchor.max.x - width, anchor.min.y), anchor.max);
    crate::ds::surfaces::Popover::new("alerts", anchor_left)
        .width(width)
        .show(ctx, &mut open, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(text::eyebrow(&i18n.t("alerts-title"), &t));
            ui.add_space(t.space[0]);
            let mut any = false;
            egui::ScrollArea::vertical()
                .max_height((screen.height() * 0.6).max(160.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for a in ui_state.visible(alerts) {
                        any = true;
                        let (title, sub) = alert_text(a, replica, i18n, unix_ms);
                        let mut clicked = false;
                        ui.horizontal(|ui| {
                            ui.set_min_height(t.touch(44.0));
                            crate::ds::surfaces::StatusDot::new(severity_color(a.severity, &t))
                                .size(7.0)
                                .show(ui);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.set_width(ui.available_width() - 36.0);
                                let title = ui
                                    .add(
                                        egui::Label::new(text::body(&title, &t))
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let sub = ui.add(
                                    egui::Label::new(text::small(&sub, &t).color(t.dim))
                                        .sense(egui::Sense::click()),
                                );
                                clicked = title.clicked() || sub.clicked();
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let tip = i18n.t("alerts-hide");
                                    if IconButton::new(crate::ds::icon::Icon::EyeOff)
                                        .size(28.0)
                                        .tooltip(&tip)
                                        .show(ui)
                                        .clicked()
                                    {
                                        hide = Some(a.key.clone());
                                    }
                                },
                            );
                        });
                        if clicked {
                            action = action_of(a);
                        }
                        let y = ui.cursor().min.y;
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            y,
                            egui::Stroke::new(1.0, t.line),
                        );
                    }
                });
            if !any {
                ui.add_space(t.space[1]);
                ui.label(text::small(i18n.t("alerts-empty").as_ref(), &t).color(t.dim));
                ui.add_space(t.space[1]);
            }
        });
    if let Some(k) = hide {
        ui_state.hide(&k);
    }
    if action.is_some() {
        open = false;
    }
    ui_state.open = open;
    action
}
