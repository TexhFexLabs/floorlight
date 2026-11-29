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

/// `?stats` or `?stats=1`: the frame-time overlay for device tests (P3.3.4).
pub fn stats_flag(query: &str) -> bool {
    matches!(query_param(query, "stats"), Some("" | "1" | "true"))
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
