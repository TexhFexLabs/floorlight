//! The benchmark report the app writes and `cargo xtask budget-check` reads.

use serde::{Deserialize, Serialize};

/// One scenario run on one venue. Times in milliseconds, memory in MiB.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BenchReport {
    /// `idle`, `orbit`, `toggle` or `startup`.
    pub scenario: String,
    /// `lavapipe`, `mac`, `zimaboard`, `pi4`, `pi5` (set by the runner).
    pub venue: String,
    /// The wgpu backend and adapter, e.g. `Vulkan llvmpipe`.
    pub backend: String,
    pub resolution: (u32, u32),
    pub frames: u64,
    pub frame_p50_ms: f32,
    pub frame_p95_ms: f32,
    pub frame_p99_ms: f32,
    pub input_to_present_p95_ms: Option<f32>,
    pub ws_to_present_p95_ms: Option<f32>,
    /// Frames drawn during the idle window (should be 0; `idle-live`: the throttled
    /// refreshes of the visible live sensor).
    pub idle_frames: Option<u64>,
    /// `idle-live`: frames per second over the idle window (P4.1.2).
    #[serde(default)]
    pub frames_per_s: Option<f32>,
    /// `toggle`: tap → HA-confirmed state, including the hub and HA round trip. Report
    /// only (review M11).
    #[serde(default)]
    pub tap_to_confirmed_p95_ms: Option<f32>,
    /// CPU use of the process during the measured window, in % of one core.
    pub cpu_percent: Option<f32>,
    pub rss_mb: f32,
    pub gpu_mb: f32,
    pub startup_ms: Option<f32>,
    /// `orbit`, `orbit-lit`: p95 of the frames that re-rendered the sun's shadow map
    /// (P5.2.2); those frames are not in `frame_p95_ms`. Report only.
    #[serde(default)]
    pub shadow_frame_p95_ms: Option<f32>,
    /// How often the shadow map was rendered during the run.
    #[serde(default)]
    pub shadow_renders: Option<u64>,
    /// The quality level the run used (P5.3.2).
    #[serde(default)]
    pub quality: Option<String>,
    /// How often the 3D scene was rendered during the measured window (`ui-anim`, P8.2.1).
    #[serde(default)]
    pub scene_renders: Option<u64>,
    /// `ui-anim`: p95 of the CPU part of a frame (egui layout, tessellation, encoding)
    /// before the GPU work is submitted. Report only (preview 5).
    #[serde(default)]
    pub ui_cpu_p95_ms: Option<f32>,
    /// The adapter is a low-power iGPU (`floorlight_render::low_power_igpu`, ADR 0049);
    /// `ui-anim` is judged against its own limit then (ADR 0050). `None` in reports from
    /// before ADR 0050.
    #[serde(default)]
    pub low_power_igpu: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let r = BenchReport {
            scenario: "orbit".into(),
            venue: "mac".into(),
            resolution: (800, 600),
            frames: 10,
            frame_p95_ms: 4.5,
            cpu_percent: Some(1.0),
            ..BenchReport::default()
        };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<BenchReport>(&s).unwrap(), r);
    }
}
