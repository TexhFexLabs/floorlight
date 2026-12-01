//! The browser client (P3.3.1): the shell shared with the native binary
//! (`floorlight_ui::app::Shell`) on a winit web canvas, WebGPU first and WebGL2 as the
//! fallback.
//!
//! The host itself (`host`) only builds for `wasm32`; the parts below are platform-free
//! and tested natively.

pub mod bridge;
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

#[cfg(test)]
mod tests {
    use super::*;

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
