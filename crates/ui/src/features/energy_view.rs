//! The energy card (1.3): grid, solar, battery and home power and the self-supply share,
//! as rows on the `ds` text styles. A still card: it changes only when a value does.

use crate::I18n;
use crate::ds::text;
use crate::features::energy::{FlowSummary, power_text};

/// Draws the card's rows for `flow`. Rows without a bound sensor are left out.
pub fn energy_card(ui: &mut egui::Ui, flow: &FlowSummary, i18n: &I18n) {
    let t = crate::ds::tokens(ui.ctx());
    let lang = i18n.lang();
    let row = |ui: &mut egui::Ui, key: &str, w: Option<f32>, note: Option<String>| {
        let Some(w) = w else { return };
        ui.horizontal(|ui| {
            ui.label(text::body(i18n.t(key), &t).color(t.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(text::mono(power_text(w.abs(), lang), &t));
                if let Some(n) = note {
                    ui.label(text::small(n, &t).color(t.faint));
                }
            });
        });
    };
    let dir = |w: Option<f32>, pos: &str, neg: &str| {
        w.map(|w| i18n.t(if w >= 0.0 { pos } else { neg }).into_owned())
    };
    row(ui, "energy-home", flow.home, None);
    row(ui, "energy-solar", flow.solar, None);
    row(
        ui,
        "energy-grid",
        flow.grid,
        dir(flow.grid, "energy-import", "energy-export"),
    );
    row(
        ui,
        "energy-battery",
        flow.battery,
        dir(flow.battery, "energy-discharging", "energy-charging"),
    );
    if let Some(share) = flow.self_supply() {
        let mut args = crate::FluentArgs::new();
        args.set("pct", (share * 100.0).round() as i64);
        ui.label(text::small(i18n.t_args("energy-self-supply", Some(&args)), &t).color(t.dim));
    }
}
