//! The connection banner and the F3 debug HUD.

use floorlight_core::FrameStats;
use floorlight_protocol::ConnectionState;
use fluent_bundle::FluentArgs;

use crate::i18n::I18n;

/// The banner text for a connection state; `None` while connected.
pub fn banner_text(i18n: &I18n, state: ConnectionState) -> Option<String> {
    let s = match state {
        ConnectionState::Connected => return None,
        ConnectionState::Connecting => i18n.t("conn-connecting"),
        ConnectionState::Reconnecting { attempt, .. } => {
            let mut args = FluentArgs::new();
            args.set("attempt", attempt);
            i18n.t_args("conn-reconnecting", Some(&args))
        }
        ConnectionState::AuthFailed => i18n.t("conn-auth-failed"),
        ConnectionState::Disconnected => i18n.t("conn-disconnected"),
        ConnectionState::CertificateChanged => i18n.t("conn-cert-changed"),
    };
    Some(s.into_owned())
}

/// Shows a banner at the top of the screen unless the connection is up. `ui` is the root
/// UI of the frame (`Context::run_ui`).
pub fn connection_banner(ui: &mut egui::Ui, i18n: &I18n, state: ConnectionState) {
    let Some(text) = banner_text(i18n, state) else {
        return;
    };
    let error = matches!(
        state,
        ConnectionState::AuthFailed | ConnectionState::CertificateChanged
    );
    let tk = crate::style::tokens(ui.ctx());
    let fill = if error {
        tk.alert
    } else {
        crate::style::mix(tk.warn, tk.panel, 0.45)
    };
    egui::Panel::top("connection-banner")
        .frame(egui::Frame::new().fill(fill).inner_margin(6.0))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                // white on the alert and warning fills in both themes
                ui.label(egui::RichText::new(text).color(egui::Color32::WHITE)); // style-ok: text on a status fill
            });
        });
}

/// Frames per second (from the median) and the p95 frame time in ms.
pub fn hud_values(stats: &FrameStats) -> (f32, f32) {
    let p50 = stats.p50();
    let fps = if p50 > 0.0 { 1000.0 / p50 } else { 0.0 };
    (fps, stats.p95())
}

/// Frame-time and memory overlay, toggled with F3.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DebugHud {
    pub visible: bool,
    /// The graphics API in use (the web client shows WebGPU or WebGL2); empty: no row.
    pub backend: &'static str,
    /// The active quality level (P5.3.2); empty: no row.
    pub quality: &'static str,
}

impl DebugHud {
    pub fn show(
        &self,
        ctx: &egui::Context,
        chrome: &mut crate::chrome::Chrome,
        i18n: &I18n,
        stats: &FrameStats,
        rss: Option<u64>,
        gpu_bytes: u64,
    ) {
        if !self.visible {
            return;
        }
        let (fps, p95) = hud_values(stats);
        let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
        chrome.show_with(
            ctx,
            crate::chrome::Slot::BottomLeft,
            "floorlight-debug-hud",
            |a| a.interactable(false),
            |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    egui::Grid::new("debug-hud-grid").show(ui, |ui| {
                        ui.label(i18n.t("hud-fps"));
                        ui.monospace(format!("{fps:.0}"));
                        ui.end_row();
                        ui.label(i18n.t("hud-p95"));
                        ui.monospace(format!("{p95:.2} ms"));
                        ui.end_row();
                        ui.label(i18n.t("hud-ram"));
                        ui.monospace(
                            rss.map_or_else(|| "–".to_owned(), |b| format!("{:.0} MiB", mib(b))),
                        );
                        ui.end_row();
                        if !self.quality.is_empty() {
                            ui.label(i18n.t("hud-quality"));
                            ui.monospace(self.quality);
                            ui.end_row();
                        }
                        if !self.backend.is_empty() {
                            ui.label(i18n.t("hud-backend"));
                            ui.monospace(self.backend);
                            ui.end_row();
                        }
                        ui.label(i18n.t("hud-gpu"));
                        ui.monospace(format!("{:.1} MiB", mib(gpu_bytes)));
                        ui.end_row();
                    });
                });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(f: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let ctx = egui::Context::default();
        let mut f = f;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
        // no GPU here: the font atlas upload is dropped on purpose
        out.textures_delta.clear();
        out
    }

    #[test]
    fn banner_only_when_not_connected() {
        let i = I18n::new("en");
        assert_eq!(banner_text(&i, ConnectionState::Connected), None);
        assert_eq!(
            banner_text(
                &i,
                ConnectionState::Reconnecting {
                    attempt: 2,
                    retry_in_ms: 2000
                }
            )
            .unwrap(),
            "Connection lost. Reconnecting (attempt 2) …"
        );
        assert!(
            banner_text(&I18n::new("de"), ConnectionState::AuthFailed)
                .unwrap()
                .contains("Einstellungen")
        );
    }

    /// The HUD showed the 0.95th percentile (the fastest frame) as "p95".
    #[test]
    fn hud_shows_the_real_p95() {
        let mut stats = FrameStats::new();
        for ms in 1..=100 {
            stats.record_ms(ms as f32);
        }
        let (fps, p95) = hud_values(&stats);
        assert!((p95 - 95.0).abs() <= 0.25, "{p95}");
        assert!((fps - 20.0).abs() < 0.2, "{fps}");
    }

    #[test]
    fn banner_and_hud_paint_headless() {
        let i = I18n::new("de");
        let mut stats = FrameStats::new();
        stats.record_ms(8.0);
        let out = run(|ui| {
            connection_banner(ui, &i, ConnectionState::Connecting);
            DebugHud {
                visible: true,
                backend: "WebGPU",
                quality: "high",
            }
            .show(
                ui.ctx(),
                &mut Default::default(),
                &i,
                &stats,
                Some(100 << 20),
                5 << 20,
            );
        });
        assert!(!out.shapes.is_empty());
    }

    #[test]
    fn nothing_painted_when_connected_and_hud_hidden() {
        let i = I18n::new("en");
        let stats = FrameStats::new();
        let out = run(|ui| {
            connection_banner(ui, &i, ConnectionState::Connected);
            DebugHud::default().show(ui.ctx(), &mut Default::default(), &i, &stats, None, 0);
        });
        assert!(out.shapes.is_empty());
    }
}
