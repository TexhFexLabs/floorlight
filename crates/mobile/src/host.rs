//! The iOS side of the shell (`floorlight_ui::app::Host`, ADR 0071): egui input from the
//! touch and keyboard queues, platform output back to Swift, device settings in the app's
//! data directory, and the CAMetalLayer surface.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use floorlight_house::import::Import;
use floorlight_ui::I18n;
use floorlight_ui::app::Host;
use floorlight_ui::app::host::{DevicePrefs, PickedFile};
use floorlight_ui::app::settings::{DeviceSettings, OskMode, ProcessInfo};

use crate::keys::{KeyboardMode, keyboard_mode};
use crate::platform::Platform;
use crate::surface::Layer;
use crate::touch::TouchMapper;

/// The device settings file in the data directory (`k=v;k=v`, the web client's format).
pub const SETTINGS_FILE: &str = "device-settings.txt";

/// The defaults of a fresh iOS install: the system keyboard instead of the built-in
/// on-screen keyboard (ADR 0071).
pub fn ios_defaults() -> DeviceSettings {
    DeviceSettings {
        osk: OskMode::Never,
        ..DeviceSettings::default()
    }
}

/// Reads the stored device settings; a missing or unreadable file gives the defaults.
pub fn load_settings(data_dir: &std::path::Path) -> DeviceSettings {
    match std::fs::read_to_string(data_dir.join(SETTINGS_FILE)) {
        Ok(text) => DeviceSettings::parse_pairs(&text),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %e, "cannot read the device settings");
            }
            ios_defaults()
        }
    }
}

/// Stores the device settings atomically (temp file + rename).
///
/// # Errors
/// The file cannot be written.
pub fn save_settings(data_dir: &std::path::Path, s: &DeviceSettings) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let tmp = data_dir.join(format!("{SETTINGS_FILE}.tmp"));
    std::fs::write(&tmp, s.to_pairs())?;
    std::fs::rename(tmp, data_dir.join(SETTINGS_FILE))
}

/// Milliseconds after local midnight for a UTC offset in seconds.
fn local_day_ms(unix_ms: u64, utc_offset_s: i32) -> u64 {
    const DAY: i64 = 86_400_000;
    let local = i64::try_from(unix_ms).unwrap_or(i64::MAX) + i64::from(utc_offset_s) * 1000;
    u64::try_from(local.rem_euclid(DAY)).unwrap_or(0)
}

/// The platform side of the shell on iOS.
pub struct MobileHost {
    pub(crate) platform: Arc<dyn Platform>,
    /// egui input since the last frame.
    pub(crate) events: Vec<egui::Event>,
    pub(crate) touch: TouchMapper,
    /// egui's context (its zoom factor converts pixels to points).
    pub(crate) egui_ctx: egui::Context,
    start: Instant,
    /// The drawable's size in physical pixels and UIKit's scale.
    pub(crate) size_px: (u32, u32),
    pub(crate) scale: f64,
    pub(crate) data_dir: PathBuf,
    pub(crate) settings: DeviceSettings,
    pub(crate) process: ProcessInfo,
    /// A RoomPlan scan (or another file) handed in by Swift, for the shell's import flow.
    pub(crate) import: Option<Result<Import, String>>,
    pub(crate) picked: Option<PickedFile>,
    /// The layer the surface draws into (for a surface that must be created again).
    pub(crate) layer: Option<Layer>,
    /// Swift was asked for a frame since the last one started.
    pub(crate) redraw_requested: bool,
    keyboard: KeyboardMode,
    /// The first run, until the app is paired or in the demo.
    pub(crate) first_run: Option<crate::first_run::FirstRun>,
    /// What the first run asked for in the last frame.
    pub(crate) first_run_request: Option<crate::first_run::Request>,
    /// The device has a camera for the QR scanner.
    pub(crate) can_scan: bool,
    /// The system keyboard's height over the view, in UIKit points.
    pub(crate) keyboard_inset: f32,
    /// The local time zone's offset from UTC, in seconds.
    pub(crate) utc_offset_s: i32,
}

impl MobileHost {
    pub fn new(
        platform: Arc<dyn Platform>,
        egui_ctx: egui::Context,
        data_dir: PathBuf,
        process: ProcessInfo,
    ) -> Self {
        let settings = load_settings(&data_dir);
        Self {
            platform,
            events: Vec::new(),
            touch: TouchMapper::default(),
            egui_ctx,
            start: Instant::now(),
            size_px: (0, 0),
            scale: 1.0,
            data_dir,
            settings,
            process,
            import: None,
            picked: None,
            layer: None,
            redraw_requested: false,
            keyboard: KeyboardMode::Hidden,
            first_run: None,
            first_run_request: None,
            can_scan: false,
            keyboard_inset: 0.0,
            utc_offset_s: 0,
        }
    }

    /// The screen in egui points (physical pixels over scale × UI zoom), without the
    /// part the system keyboard covers: egui's dialogs then centre above the keyboard,
    /// while the 3D view keeps the whole surface.
    pub fn screen_points(&self) -> egui::Vec2 {
        let zoom = self.egui_ctx.zoom_factor().max(f32::EPSILON);
        let ppp = self.scale as f32 * zoom;
        let full = egui::vec2(self.size_px.0 as f32, self.size_px.1 as f32) / ppp.max(f32::EPSILON);
        egui::vec2(
            full.x,
            (full.y - self.keyboard_inset / zoom).max(full.y.min(1.0)),
        )
    }
}

impl Host for MobileHost {
    /// A phone or tablet: quality Auto starts at Mobile (ADR 0065).
    fn touch_device(&self) -> bool {
        true
    }

    fn request_redraw(&mut self) {
        if !self.redraw_requested {
            self.redraw_requested = true;
            self.platform.request_redraw();
        }
    }

    fn egui_input(&mut self) -> egui::RawInput {
        let size = self.screen_points();
        let mut raw = egui::RawInput {
            screen_rect: (size.x > 0.0 && size.y > 0.0)
                .then(|| egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.start.elapsed().as_secs_f64()),
            focused: true,
            max_texture_side: Some(floorlight_render::MAX_ASSET_TEXTURE as usize),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.scale as f32);
        raw
    }

    fn egui_output(&mut self, output: egui::PlatformOutput) {
        for cmd in &output.commands {
            match cmd {
                egui::OutputCommand::CopyText(t) => self.platform.copy_text(t),
                egui::OutputCommand::OpenUrl(u) => self.platform.open_url(&u.url),
                egui::OutputCommand::CopyImage(_)
                | egui::OutputCommand::TextSelectionSettled(_) => {}
            }
        }
        let mode = keyboard_mode(&output, self.settings.osk);
        if mode != self.keyboard {
            self.keyboard = mode;
            self.platform.set_keyboard(mode);
        }
    }

    fn recreate_surface(&mut self, instance: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        let layer = self.layer?;
        crate::surface::create(instance, layer)
            .map_err(|e| tracing::error!(error = %e, "cannot recreate the surface"))
            .ok()
    }

    fn unix_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn local_day_ms(&self) -> u64 {
        local_day_ms(self.unix_ms(), self.utc_offset_s)
    }

    /// "Import …" on iOS scans a room with RoomPlan (ADR 0074); the JSON comes back
    /// through `fl_app_scanned` and [`Host::take_import`].
    fn pick_import(&mut self) {
        self.platform.request_scan(crate::platform::ScanKind::Room);
    }

    fn take_import(&mut self) -> Option<Result<Import, String>> {
        self.import.take()
    }

    fn save_conflict(&mut self, doc: &str) -> Result<String, String> {
        let name = format!("house-conflict-{}.ron", self.unix_ms() / 1000);
        let path = self.data_dir.join(&name);
        std::fs::write(&path, doc).map_err(|e| e.to_string())?;
        Ok(path.display().to_string())
    }

    fn prefs(&mut self) -> DevicePrefs {
        self.settings.prefs.clone()
    }

    fn set_prefs(&mut self, prefs: &DevicePrefs) {
        self.settings.prefs = prefs.clone();
        if let Err(e) = save_settings(&self.data_dir, &self.settings) {
            tracing::warn!(error = %e, "cannot store the viewer preferences");
        }
    }

    fn process_info(&self) -> ProcessInfo {
        self.process.clone()
    }

    fn device_settings(&mut self) -> DeviceSettings {
        self.settings.clone()
    }

    fn set_device_settings(&mut self, s: &DeviceSettings) -> Result<(), String> {
        s.validate().map_err(|e| e.key().to_owned())?;
        save_settings(&self.data_dir, s).map_err(|e| e.to_string())?;
        self.settings = s.clone();
        Ok(())
    }

    fn take_file(&mut self) -> Option<PickedFile> {
        self.picked.take()
    }

    fn host_ui(&mut self, ctx: &egui::Context, i18n: &I18n) {
        if let Some(f) = &mut self.first_run
            && let Some(r) = f.show(ctx, i18n, self.can_scan)
        {
            self.first_run_request = Some(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::tests::Recorder;

    fn host(dir: &std::path::Path) -> (MobileHost, Arc<Recorder>) {
        let rec = Arc::new(Recorder::default());
        let h = MobileHost::new(
            rec.clone(),
            egui::Context::default(),
            dir.to_path_buf(),
            ProcessInfo::default(),
        );
        (h, rec)
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-mobile-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_fresh_install_uses_the_system_keyboard_and_settings_persist() {
        let dir = temp("settings");
        let (mut h, _) = host(&dir);
        assert_eq!(h.device_settings().osk, OskMode::Never);
        let mut s = h.device_settings();
        s.osk = OskMode::Auto;
        s.language = Some("de".into());
        h.set_device_settings(&s).unwrap();
        let (mut again, _) = host(&dir);
        assert_eq!(again.device_settings().osk, OskMode::Auto);
        assert_eq!(again.device_settings().language.as_deref(), Some("de"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_local_day_follows_the_time_zone() {
        // 2026-12-12 23:30 UTC is 00:30 the next day in UTC+1, 18:30 in UTC-5
        let t = 1_797_118_200_000 % 86_400_000 + 20_000 * 86_400_000;
        assert_eq!(local_day_ms(t, 0), 84_600_000);
        assert_eq!(local_day_ms(t, 3_600), 1_800_000);
        assert_eq!(local_day_ms(t, -5 * 3_600), 66_600_000);
    }

    #[test]
    fn redraw_is_requested_from_swift_once_per_frame() {
        let dir = temp("redraw");
        let (mut h, rec) = host(&dir);
        h.request_redraw();
        h.request_redraw();
        assert_eq!(rec.count("redraw"), 1);
        h.redraw_requested = false;
        h.request_redraw();
        assert_eq!(rec.count("redraw"), 2);
    }

    #[test]
    fn egui_input_is_in_points_and_drains_the_queue() {
        let dir = temp("input");
        let (mut h, _) = host(&dir);
        h.size_px = (1170, 2532);
        h.scale = 3.0;
        h.events.push(egui::Event::PointerGone);
        let raw = h.egui_input();
        let r = raw.screen_rect.unwrap();
        assert!((r.width() - 390.0).abs() < 0.01 && (r.height() - 844.0).abs() < 0.01);
        assert_eq!(raw.events.len(), 1);
        assert_eq!(
            raw.viewports[&egui::ViewportId::ROOT].native_pixels_per_point,
            Some(3.0)
        );
        assert!(h.egui_input().events.is_empty());
    }

    #[test]
    fn the_keyboard_shortens_egui_screen() {
        let dir = temp("kbinset");
        let (mut h, _) = host(&dir);
        h.size_px = (1170, 2532);
        h.scale = 3.0;
        h.keyboard_inset = 300.0;
        let r = h.egui_input().screen_rect.unwrap();
        assert!((r.height() - 544.0).abs() < 0.01, "{r:?}");
        h.keyboard_inset = 5000.0;
        assert!(h.egui_input().screen_rect.unwrap().height() >= 1.0);
    }

    #[test]
    fn keyboard_changes_and_clipboard_reach_swift() {
        let dir = temp("kbd");
        let (mut h, rec) = host(&dir);
        let mut out = egui::PlatformOutput {
            ime: Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: egui::Rect::ZERO,
                cursor_rect: egui::Rect::ZERO,
                should_interrupt_composition: false,
            }),
            ..Default::default()
        };
        out.commands.push(egui::OutputCommand::CopyText("x".into()));
        h.egui_output(out.clone());
        h.egui_output(out);
        h.egui_output(egui::PlatformOutput::default());
        assert_eq!(
            rec.calls(),
            ["copy:x", "keyboard:1", "copy:x", "keyboard:0"]
        );
    }

    #[test]
    fn conflicts_go_to_the_data_directory() {
        let dir = temp("conflict");
        std::fs::create_dir_all(&dir).unwrap();
        let (mut h, _) = host(&dir);
        let path = h.save_conflict("(doc)").unwrap();
        assert!(path.starts_with(dir.to_str().unwrap()));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "(doc)");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
