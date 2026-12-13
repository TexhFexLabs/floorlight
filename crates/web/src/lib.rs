//! The browser client (P3.3.1): the shell shared with the native binary
//! (`floorlight_ui::app::Shell`) on a winit web canvas, WebGPU first and WebGL2 as the
//! fallback.
//!
//! The host itself (`host`) only builds for `wasm32`; the parts below are platform-free
//! and tested natively.

pub mod bridge;
#[cfg(feature = "demo-site")]
pub mod demo_core;
pub mod mock;

#[cfg(target_arch = "wasm32")]
mod host;
#[cfg(target_arch = "wasm32")]
mod transport;

/// The value of `key` in a URL query string (`?a=1&b=2`, with or without the `?`).
/// A key without `=` has the value `""`.
pub fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .trim_start_matches('?')
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

/// The deep link in the page's query (ADR 0073): `?room=…&show=…&view=…&page=…`, the same
/// parameters as `floorlight://open?…`. `None` when the query names none of them or is
/// malformed (the page then opens as usual; the error is logged).
pub fn deep_link(query: &str) -> Option<floorlight_core::deeplink::DeepLink> {
    match floorlight_core::deeplink::DeepLink::parse(query) {
        Ok(l) if !l.is_empty() => Some(l),
        Ok(_) => None,
        Err(e) => {
            tracing::warn!(error = %e, "ignoring the deep link in the URL");
            None
        }
    }
}

/// `?gallery` or `?gallery=1`: the component gallery (P8.1.9); `?gallery=objects` opens
/// it on its Objects page (P8.10.2).
pub fn gallery_flag(query: &str) -> bool {
    matches!(
        query_param(query, "gallery"),
        Some("" | "1" | "true" | "objects")
    )
}

/// `?gallery=objects` (P8.10.2).
pub fn gallery_objects_flag(query: &str) -> bool {
    query_param(query, "gallery") == Some("objects")
}

/// `?stats` or `?stats=1`: the frame-time overlay for device tests (P3.3.4).
pub fn stats_flag(query: &str) -> bool {
    matches!(query_param(query, "stats"), Some("" | "1" | "true"))
}

/// Gaps longer than this are idle pauses, not frames (render on demand).
pub const IDLE_GAP_MS: f64 = 250.0;

/// The time between presented frames, which is what the user sees (review I7). In a
/// browser the CPU time of one frame hides the GPU: submit does not wait for it.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameClock {
    last: Option<f64>,
}

impl FrameClock {
    /// A frame was presented at `now_ms`; returns the interval since the previous one,
    /// or `None` for the first frame after an idle pause.
    pub fn presented(&mut self, now_ms: f64) -> Option<f32> {
        let interval = self
            .last
            .map(|t| now_ms - t)
            .filter(|d| (0.0..=IDLE_GAP_MS).contains(d));
        self.last = Some(now_ms);
        interval.map(|d| d as f32)
    }
}

/// Which GPU backends to try, in order. `?backend=webgl2` skips WebGPU (for tests and for
/// browsers whose WebGPU is broken).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendChoice {
    WebGpuThenWebGl2,
    WebGl2Only,
}

pub fn backend_choice(query: &str) -> BackendChoice {
    match query_param(query, "backend") {
        Some("webgl2" | "webgl" | "gl") => BackendChoice::WebGl2Only,
        _ => BackendChoice::WebGpuThenWebGl2,
    }
}

/// Host operating system detected from browser `navigator.userAgent` and `navigator.platform`
/// so egui maps Command (`⌘`) on macOS/iOS and Ctrl on Windows/Linux (F13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserOs {
    Mac,
    Ios,
    Windows,
    Android,
    Linux,
    Unknown,
}

impl BrowserOs {
    pub fn is_mac(self) -> bool {
        matches!(self, Self::Mac | Self::Ios)
    }
}

pub fn detect_browser_os(user_agent: &str, platform: &str) -> BrowserOs {
    let ua = user_agent.to_ascii_lowercase();
    let plat = platform.to_ascii_lowercase();
    if ua.contains("iphone") || ua.contains("ipad") || ua.contains("ipod") {
        BrowserOs::Ios
    } else if ua.contains("android") {
        BrowserOs::Android
    } else if ua.contains("mac") || plat.contains("mac") {
        BrowserOs::Mac
    } else if ua.contains("win") || plat.contains("win") {
        BrowserOs::Windows
    } else if ua.contains("linux") || ua.contains("x11") || plat.contains("linux") {
        BrowserOs::Linux
    } else {
        BrowserOs::Unknown
    }
}

/// Clipboard keyboard shortcut recognized in the web host (F13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

pub fn clipboard_action(
    is_mac: bool,
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: &str,
) -> Option<ClipboardAction> {
    let cmd = if is_mac { meta && !ctrl } else { ctrl && !meta };
    if !cmd || alt || shift {
        return None;
    }
    if key.eq_ignore_ascii_case("c") {
        Some(ClipboardAction::Copy)
    } else if key.eq_ignore_ascii_case("x") {
        Some(ClipboardAction::Cut)
    } else if key.eq_ignore_ascii_case("v") {
        Some(ClipboardAction::Paste)
    } else {
        None
    }
}

/// Whether the canvas `keydown` listener should call `preventDefault()` (F13).
/// Returns `false` for Paste (`Cmd/Ctrl+V`) so the browser fires a synchronous native
/// `paste` event with `clipboardData` (works over HTTP/HTTPS and inside HA ingress without
/// permission prompts), and for standard browser navigation/DevTools keys.
pub fn should_prevent_keydown(
    is_mac: bool,
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: &str,
) -> bool {
    if clipboard_action(is_mac, meta, ctrl, alt, shift, key) == Some(ClipboardAction::Paste) {
        return false;
    }
    if matches!(key, "F5" | "F12") {
        return false;
    }
    let cmd = if is_mac { meta } else { ctrl };
    if cmd && !alt && !shift && matches!(key.to_ascii_lowercase().as_str(), "r" | "w" | "t" | "l") {
        return false;
    }
    if cmd && (shift || alt) && key.eq_ignore_ascii_case("i") {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_os_and_clipboard_shortcuts() {
        assert_eq!(
            detect_browser_os(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15",
                "MacIntel"
            ),
            BrowserOs::Mac
        );
        assert_eq!(
            detect_browser_os("Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)", "iPad"),
            BrowserOs::Ios
        );
        assert_eq!(
            detect_browser_os("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Win32"),
            BrowserOs::Windows
        );
        assert_eq!(
            detect_browser_os("Mozilla/5.0 (X11; Linux x86_64)", "Linux x86_64"),
            BrowserOs::Linux
        );
        // macOS uses Cmd (meta), Windows/Linux uses Ctrl
        assert_eq!(
            clipboard_action(true, true, false, false, false, "c"),
            Some(ClipboardAction::Copy)
        );
        assert_eq!(
            clipboard_action(true, true, false, false, false, "v"),
            Some(ClipboardAction::Paste)
        );
        assert_eq!(clipboard_action(true, false, true, false, false, "c"), None);
        assert_eq!(
            clipboard_action(false, false, true, false, false, "x"),
            Some(ClipboardAction::Cut)
        );
        // Paste must not preventDefault so the browser fires the native DOM paste event,
        // while Cmd+A / Cmd+C / Cmd+S must preventDefault so the browser does not hijack them.
        assert!(!should_prevent_keydown(
            true, true, false, false, false, "v"
        ));
        assert!(!should_prevent_keydown(
            false, false, true, false, false, "v"
        ));
        assert!(should_prevent_keydown(true, true, false, false, false, "a"));
        assert!(should_prevent_keydown(true, true, false, false, false, "c"));
        assert!(should_prevent_keydown(true, true, false, false, false, "s"));
        assert!(!should_prevent_keydown(
            true, true, false, false, false, "r"
        ));
        assert!(!should_prevent_keydown(
            false, false, false, false, false, "F12"
        ));
    }

    /// Review I7: the overlay shows the time between presented frames, not the CPU time
    /// of one frame (browsers do not wait for the GPU in submit). The first frame after an
    /// idle pause has no interval.
    #[test]
    fn frame_clock_reports_intervals_between_frames() {
        let mut c = FrameClock::default();
        assert_eq!(c.presented(1000.0), None, "first frame");
        assert_eq!(c.presented(1016.5), Some(16.5));
        assert_eq!(c.presented(1050.0), Some(33.5));
        assert_eq!(c.presented(3000.0), None, "after an idle pause");
        assert_eq!(c.presented(3017.0), Some(17.0));
    }

    #[test]
    fn deep_link_reads_the_shared_parameters_beside_web_flags() {
        let l = deep_link("?demo&lang=de&room=kitchen&page=3d").unwrap();
        assert_eq!(l.room.as_deref(), Some("kitchen"));
        assert_eq!(l.page, Some(floorlight_core::deeplink::DeepPage::Scene3d));
        assert_eq!(deep_link("?demo&stats"), None);
        assert_eq!(deep_link("?page=nonsense"), None);
    }

    #[test]
    fn query_params() {
        assert_eq!(query_param("?a=1&b=2", "b"), Some("2"));
        assert_eq!(query_param("a=1&stats", "stats"), Some(""));
        assert_eq!(query_param("", "a"), None);
        assert_eq!(query_param("?ab=1", "a"), None);
    }

    #[test]
    fn stats_flag_is_parsed() {
        assert!(stats_flag("?stats=1"));
        assert!(stats_flag("?backend=webgl2&stats"));
        assert!(!stats_flag("?stats=0"));
        assert!(!stats_flag(""));
        assert!(gallery_flag("?gallery=1") && gallery_flag("?a=b&gallery"));
        assert!(!gallery_flag("?gallery=0"));
        assert!(gallery_flag("?gallery=objects") && gallery_objects_flag("?gallery=objects"));
        assert!(!gallery_objects_flag("?gallery=1"));
    }

    #[test]
    fn webgl2_can_be_forced() {
        assert_eq!(backend_choice(""), BackendChoice::WebGpuThenWebGl2);
        assert_eq!(backend_choice("?backend=webgl2"), BackendChoice::WebGl2Only);
        assert_eq!(
            backend_choice("?backend=webgpu"),
            BackendChoice::WebGpuThenWebGl2
        );
    }
}
