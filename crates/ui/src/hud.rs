//! The connection banner (P8.3.4: the mockup's four looks, top centre of the stage) and
//! the F3 debug HUD (mono, faint, on glass).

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

/// What the connection banner shows (P8.3.4, the four mockup banners).
#[derive(Clone, Debug, PartialEq)]
pub struct BannerModel {
    pub kind: crate::ds::surfaces::BannerKind,
    pub text: String,
    /// A dim note on the right ("Controls paused", "in 4 s").
    pub note: Option<String>,
    /// An action link and the settings tab it opens.
    pub action: Option<(String, crate::panels::settings::Tab)>,
}

/// The banner for a connection state; `None` while connected. `admin`: only an admin can
/// sign in to Home Assistant again, so only an admin gets that link.
pub fn banner_model(i18n: &I18n, state: ConnectionState, admin: bool) -> Option<BannerModel> {
    use crate::ds::surfaces::BannerKind;
    use crate::panels::settings::Tab;
    let text = banner_text(i18n, state)?;
    let link = |key: &str, tab| Some((i18n.t(key).into_owned(), tab));
    let (kind, note, action) = match state {
        ConnectionState::Connected => return None,
        ConnectionState::Connecting => (
            BannerKind::Warn,
            Some(i18n.t("conn-note-paused").into_owned()),
            None,
        ),
        ConnectionState::Reconnecting { retry_in_ms, .. } => {
            let mut args = FluentArgs::new();
            args.set("s", retry_in_ms.div_ceil(1000));
            (
                BannerKind::Warn,
                Some(i18n.t_args("conn-retry-in", Some(&args)).into_owned()),
                None,
            )
        }
        ConnectionState::Disconnected => (BannerKind::Warn, None, None),
        ConnectionState::AuthFailed => (
            BannerKind::Alert,
            None,
            if admin {
                link("conn-open-settings", Tab::HomeAssistant)
            } else {
                None
            },
        ),
        // the hub address and pairing live under Settings → This device
        ConnectionState::CertificateChanged => {
            (BannerKind::Alert, None, link("conn-repair", Tab::Device))
        }
    };
    Some(BannerModel {
        kind,
        text,
        note,
        action,
    })
}

/// The banner's widest size on the stage, logical px.
pub const BANNER_MAX_W: f32 = 640.0;

/// Shows the connection banner at the top centre of `stage` (the 3D stage: right of the
/// rail, below the header) unless the connection is up. Returns the settings tab its
/// action asks for.
pub fn connection_banner_in(
    ctx: &egui::Context,
    stage: egui::Rect,
    i18n: &I18n,
    state: ConnectionState,
    admin: bool,
) -> Option<crate::panels::settings::Tab> {
    let m = banner_model(i18n, state, admin)?;
    let w = (stage.width() - 32.0).clamp(160.0, BANNER_MAX_W);
    let mut open = None;
    egui::Area::new(egui::Id::unique("connection-banner"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(egui::pos2(stage.center().x, stage.min.y + 16.0))
        .show(ctx, |ui| {
            ui.set_max_width(w);
            let mut b = crate::ds::surfaces::Banner::new(m.kind, &m.text);
            if let Some(n) = &m.note {
                b = b.note(n);
            }
            if let Some((label, _)) = &m.action {
                b = b.action(label);
            }
            if b.show(ui).1 {
                open = m.action.as_ref().map(|a| a.1);
            }
        });
    open
}

/// [`connection_banner_in`] over the whole of `ui` (tools without the shell chrome).
pub fn connection_banner(
    ui: &mut egui::Ui,
    i18n: &I18n,
    state: ConnectionState,
) -> Option<crate::panels::settings::Tab> {
    connection_banner_in(ui.ctx(), ui.max_rect(), i18n, state, true)
}

/// Frames per second (from the median) and the p95 frame time in ms.
pub fn hud_values(stats: &FrameStats) -> (f32, f32) {
    let p50 = stats.p50();
    let fps = if p50 > 0.0 { 1000.0 / p50 } else { 0.0 };
    (fps, stats.p95())
}

/// Frame-time and memory overlay, toggled with F3.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DebugHud {
    pub visible: bool,
    /// The graphics API in use (the web client shows WebGPU or WebGL2); empty: no row.
    pub backend: &'static str,
    /// The active quality level (P5.3.2); empty: no row.
    pub quality: &'static str,
    /// The effective DPR the 3D scene is drawn at: display scale × render scale (ADR
    /// 0065, for measuring on phones); 0: no row.
    pub render_dpr: f32,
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
                let t = crate::ds::tokens(ui.ctx());
                // a phone gets one compact block instead of the table (it covered the
                // scene and the bottom bar)
                if ui.ctx().content_rect().width() < crate::ds::layout::Breakpoint::PHONE_MAX {
                    let mut line = format!("{fps:.0} fps · p95 {p95:.1} ms");
                    if self.render_dpr > 0.0 {
                        line.push_str(&format!(" · dpr {:.2}", self.render_dpr));
                    }
                    if !self.quality.is_empty() {
                        line.push_str(" · ");
                        line.push_str(self.quality);
                    }
                    if !self.backend.is_empty() {
                        line.push_str(" · ");
                        line.push_str(self.backend);
                    }
                    egui::Frame::new()
                        .fill(t.panel)
                        .stroke(egui::Stroke::new(1.0, t.line2))
                        .corner_radius(t.radius.button)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_max_width(220.0);
                            ui.add(
                                egui::Label::new(
                                    crate::ds::text::mono(line, &t)
                                        .size(t.size.eyebrow - 1.0)
                                        .color(t.dim),
                                )
                                .wrap(),
                            );
                        });
                    return;
                }
                ui.style_mut().override_font_id = Some(crate::ds::text::font(
                    crate::ds::text::Weight::Mono,
                    t.size.small,
                ));
                ui.visuals_mut().override_text_color = Some(t.faint);
                egui::Frame::new()
                    .fill(t.glass)
                    .stroke(egui::Stroke::new(1.0, t.line2))
                    .corner_radius(t.radius.input)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        egui::Grid::new("debug-hud-grid").show(ui, |ui| {
                            ui.label(i18n.t("hud-fps"));
                            ui.monospace(format!("{fps:.0}"));
                            ui.end_row();
                            ui.label(i18n.t("hud-p95"));
                            ui.monospace(format!("{p95:.2} ms"));
                            ui.end_row();
                            ui.label(i18n.t("hud-ram"));
                            ui.monospace(
                                rss.map_or_else(
                                    || "–".to_owned(),
                                    |b| format!("{:.0} MiB", mib(b)),
                                ),
                            );
                            ui.end_row();
                            if !self.quality.is_empty() {
                                ui.label(i18n.t("hud-quality"));
                                ui.monospace(self.quality);
                                ui.end_row();
                            }
                            if self.render_dpr > 0.0 {
                                ui.label(i18n.t("hud-dpr"));
                                ui.monospace(format!("{:.2}", self.render_dpr));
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

    /// P8.3.4: the four mockup banners: warn with a note, alert with an action.
    #[test]
    fn banner_models_follow_the_mockup() {
        use crate::ds::surfaces::BannerKind;
        use crate::panels::settings::Tab;
        let i = I18n::new("de");
        let m = banner_model(&i, ConnectionState::Connecting, true).unwrap();
        assert_eq!(
            (m.kind, m.note.as_deref()),
            (BannerKind::Warn, Some("Bedienung pausiert"))
        );
        let m = banner_model(
            &i,
            ConnectionState::Reconnecting {
                attempt: 2,
                retry_in_ms: 3_500,
            },
            true,
        )
        .unwrap();
        assert_eq!(
            (m.kind, m.note.as_deref()),
            (BannerKind::Warn, Some("in 4 s"))
        );
        let m = banner_model(&i, ConnectionState::AuthFailed, true).unwrap();
        assert_eq!(m.kind, BannerKind::Alert);
        assert_eq!(
            m.action,
            Some(("Einstellungen öffnen".into(), Tab::HomeAssistant))
        );
        let m = banner_model(&i, ConnectionState::AuthFailed, false).unwrap();
        assert_eq!(m.action, None, "only an admin can sign in again");
        let m = banner_model(&i, ConnectionState::CertificateChanged, false).unwrap();
        assert_eq!(m.action, Some(("Neu koppeln".into(), Tab::Device)));
        assert!(banner_model(&i, ConnectionState::Connected, true).is_none());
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
                quality: "mobile",
                render_dpr: 1.5,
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
