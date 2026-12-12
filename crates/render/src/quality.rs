//! Quality presets (P5.3.2): MSAA, shadow map size, render scale and spot cones per
//! device; High adds contact shadows (half-resolution SSAO, ADR 0052); Ultra adds
//! supersampling, soft shadows and the edge glow (ADR 0045, 0056); smooth edges are on at
//! every level since ADR 0064.

/// A device's quality level. `Auto` is resolved to `Low` or `High` before use.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality {
    Low,
    Medium,
    High,
    /// High plus supersampling, 16-tap PCF and the edge glow (ADR 0045). Desktop only,
    /// never picked by Auto.
    Ultra,
    #[default]
    Auto,
}

/// No side of the scene target exceeds this (ADR 0035).
pub const MAX_SCENE_SIDE: u32 = 4096;

/// The size the scene is drawn at: the window scaled, at least 1 × 1. Below 1 it never
/// exceeds the window; above 1 (Ultra) the scale drops so no side exceeds
/// [`MAX_SCENE_SIDE`], keeping the aspect.
pub fn scene_size(window: (u32, u32), scale: f32) -> (u32, u32) {
    let (w, h) = (window.0.max(1), window.1.max(1));
    if scale <= 1.0 {
        let f = |v: u32| ((v as f32 * scale).round() as u32).clamp(1, v);
        return (f(w), f(h));
    }
    let cap = MAX_SCENE_SIDE as f32;
    let s = scale.min(cap / w as f32).min(cap / h as f32).max(1.0);
    let f = |v: u32| ((v as f32 * s).round() as u32).clamp(1, MAX_SCENE_SIDE.max(v));
    (f(w), f(h))
}

/// [`scene_size`] of the window fitted to the adapter's `max_dim`, and fitted again after
/// the scale (review M4: Ultra's ×1.25 must not pass an adapter limit below 4096).
pub fn scene_size_within(window: (u32, u32), scale: f32, max_dim: u32) -> (u32, u32) {
    crate::limits::fit_surface(
        scene_size(crate::limits::fit_surface(window, max_dim), scale),
        max_dim,
    )
}

/// What a level turns on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct QualitySettings {
    /// 1 or 4 (lowered to 1 where the adapter cannot do 4).
    pub msaa: u32,
    /// Shadow map size (1024 or 2048).
    pub shadow: u32,
    /// Scene render scale: 0.75–1.0 draws smaller and stretches; above 1 (Ultra)
    /// supersamples, capped by [`scene_size`].
    pub scale: f32,
    /// Draw spot cones.
    pub cones: bool,
    /// Dual-Kawase backdrop blur behind glass panels (High only, ADR 0042, P8.2.2).
    pub backdrop_blur: bool,
    /// Contact shadows: half-resolution screen-space ambient occlusion (High and Ultra;
    /// ADR 0045, 0052). Never on the GL backend (WebGL2).
    pub ssao: bool,
    /// Shadow PCF taps: 9 (3 × 3) or 16 (Ultra).
    pub pcf_taps: u32,
    /// At most this many lamp lights at once (L2, ADR 0052): 8 at Low and Medium, 32 at
    /// High and Ultra.
    pub lamp_lights: u32,
    /// The theme's edge glow (Ultra only, ADR 0056 addendum 2).
    pub edge_glow: bool,
    /// The x-ray pass: wall outlines and lamp symbols faintly through what hides them
    /// (one extra draw; off at Low, ADR 0064).
    pub xray: bool,
}

impl QualitySettings {
    /// The preset of a level; `Auto` must be resolved first (it maps to High here).
    pub fn of(level: Quality) -> Self {
        match level {
            Quality::Low => Self {
                msaa: 1,
                shadow: crate::shadow::SHADOW_SIZE_LOW,
                scale: 0.75,
                cones: false,
                backdrop_blur: false,
                ssao: false,
                pcf_taps: 9,
                lamp_lights: 8,
                edge_glow: false,
                xray: false,
            },
            Quality::Medium => Self {
                msaa: 4,
                shadow: crate::shadow::SHADOW_SIZE_LOW,
                scale: 1.0,
                cones: true,
                backdrop_blur: false,
                ssao: false,
                pcf_taps: 9,
                lamp_lights: 8,
                edge_glow: false,
                xray: true,
            },
            Quality::High | Quality::Auto => Self {
                msaa: 4,
                shadow: crate::shadow::SHADOW_SIZE_HIGH,
                scale: 1.0,
                cones: true,
                backdrop_blur: true,
                ssao: true,
                pcf_taps: 9,
                lamp_lights: crate::lamps::MAX_LAMP_LIGHTS as u32,
                edge_glow: false,
                xray: true,
            },
            Quality::Ultra => Self {
                scale: 1.5,
                pcf_taps: 16,
                edge_glow: true,
                ..Self::of(Quality::High)
            },
        }
    }

    /// Adapts the supersampling to the display: 1.25 instead of 1.5 at a scale factor of
    /// 2 or more, where the pixels are dense already (ADR 0045). Other scales stay.
    pub fn for_display(mut self, pixels_per_point: f32) -> Self {
        if self.scale > 1.0 && pixels_per_point >= 2.0 {
            self.scale = 1.25;
        }
        self
    }
}

/// A low-power Intel iGPU (Apollo Lake / Gemini Lake: HD Graphics 500/505, UHD Graphics
/// 600/605), where the 2048² shadow map costs about 4.5 ms per 1080p frame (ADR 0049).
pub fn low_power_igpu(adapter_name: &str) -> bool {
    let n = adapter_name.to_ascii_uppercase();
    n.contains("(APL")
        || n.contains("(GLK")
        || [
            "HD GRAPHICS 500",
            "HD GRAPHICS 505",
            "UHD GRAPHICS 600",
            "UHD GRAPHICS 605",
        ]
        .iter()
        .any(|m| n.contains(m))
}

impl QualitySettings {
    /// The preset of a level `Auto` resolved to on `adapter_name`: like [`Self::of`], but
    /// High on a [`low_power_igpu`] uses the 1024² shadow map (ADR 0049) and no contact
    /// shadows (their half-resolution SSAO costs about 10 ms per 1080p frame there). A level
    /// the user picked by hand always uses [`Self::of`].
    pub fn auto(level: Quality, adapter_name: &str) -> Self {
        let mut s = Self::of(level);
        if matches!(level, Quality::High | Quality::Auto) && low_power_igpu(adapter_name) {
            s.shadow = crate::shadow::SHADOW_SIZE_LOW;
            s.ssao = false;
        }
        s
    }
}

/// Auto's starting level: Low on the GL backend (WebGL2, old drivers) or a V3D adapter
/// (Raspberry Pi), High otherwise.
pub fn auto_level(backend: wgpu::Backend, adapter_name: &str) -> Quality {
    if backend == wgpu::Backend::Gl || adapter_name.to_ascii_uppercase().contains("V3D") {
        Quality::Low
    } else {
        Quality::High
    }
}

impl Quality {
    /// One level lower; Low stays Low.
    pub fn step_down(self) -> Self {
        match self {
            Self::Ultra => Self::High,
            Self::High | Self::Auto => Self::Medium,
            Self::Medium | Self::Low => Self::Low,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
            Self::Auto => "auto",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "ultra" => Some(Self::Ultra),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0045: Ultra = High plus supersampling, SSAO and 16-tap PCF.
    #[test]
    fn ultra_preset_values() {
        let u = QualitySettings::of(Quality::Ultra);
        let h = QualitySettings::of(Quality::High);
        assert_eq!(
            (u.msaa, u.shadow, u.cones, u.backdrop_blur),
            (4, 2048, true, true)
        );
        assert_eq!(u.scale, 1.5);
        assert!(u.ssao);
        assert_eq!(u.pcf_taps, 16);
        assert!(h.ssao, "High has contact shadows (ADR 0052)");
        assert_eq!(h.pcf_taps, 9);
        // HiDPI (scale factor >= 2): 1.25; other levels keep their scale
        assert_eq!(u.for_display(2.0).scale, 1.25);
        assert_eq!(u.for_display(1.0).scale, 1.5);
        assert_eq!(h.for_display(2.0).scale, 1.0);
        assert_eq!(
            QualitySettings::of(Quality::Low).for_display(2.0).scale,
            0.75
        );
        assert_eq!(Quality::parse("ultra"), Some(Quality::Ultra));
        assert_eq!(Quality::Ultra.as_str(), "ultra");
        assert_eq!(Quality::Ultra.step_down(), Quality::High);
    }

    /// ADR 0045 / 0035: the supersampled scene never exceeds 4096 per side; the scale
    /// drops to fit and keeps the aspect.
    /// Review M4: on an adapter with a 2048 limit, Ultra never asks for a bigger target.
    #[test]
    fn scene_target_stays_within_the_adapter_limit() {
        let (w, h) = scene_size_within((2000, 1000), 1.25, 2048);
        assert!(w <= 2048 && h <= 2048, "{w}×{h}");
        assert_eq!(scene_size_within((2880, 1800), 1.25, 8192), (3600, 2250));
    }

    #[test]
    fn ultra_scale_capped_at_4096() {
        // 1440×900 logical on Retina = 2880×1800 × 1.25
        assert_eq!(scene_size((2880, 1800), 1.25), (3600, 2250));
        let (w, h) = scene_size((3840, 2160), 1.5);
        assert_eq!(w, 4096);
        assert!((h as f32 - 2160.0 * 4096.0 / 3840.0).abs() <= 1.0, "{h}");
        // portrait: the height caps
        assert_eq!(scene_size((2000, 3000), 1.5).1, 4096);
        // below 1: as before, never above the window
        assert_eq!(scene_size((1000, 800), 0.75), (750, 600));
        let (w, h) = scene_size((0, 0), 1.5);
        assert!(w >= 1 && h >= 1);
    }

    #[test]
    fn auto_never_picks_ultra() {
        for backend in [
            wgpu::Backend::Metal,
            wgpu::Backend::Vulkan,
            wgpu::Backend::Dx12,
            wgpu::Backend::Gl,
        ] {
            for name in ["Apple M4 Pro", "NVIDIA GeForce RTX 4090", "V3D 7.1", "x"] {
                assert_ne!(auto_level(backend, name), Quality::Ultra);
            }
        }
        // Auto's presets never carry Ultra's parts either (the contact shadows are High's)
        let a = QualitySettings::auto(Quality::Auto, "Apple M4 Pro");
        assert!(!a.edge_glow && a.scale <= 1.0 && a.pcf_taps == 9);
    }

    #[test]
    fn unknown_quality_falls_back_to_auto() {
        // an older build reading "ultra" or a typo: `None`, so the caller keeps Auto
        assert_eq!(Quality::parse("ultra2"), None);
        assert_eq!(Quality::parse(""), None);
    }

    /// ADR 0049 (preview 5): under Auto, High on a low-power Intel iGPU uses the 1024²
    /// shadow map; everything else, and every other adapter, keeps the preset.
    #[test]
    fn auto_high_on_low_power_igpu_uses_the_small_shadow_map_and_no_ssao() {
        for name in [
            "Intel(R) HD Graphics 500 (APL 2)",
            "Intel(R) HD Graphics 505 (APL 3)",
            "Intel(R) UHD Graphics 600 (GLK 2)",
            "Intel(R) UHD Graphics 605 (GLK 3)",
        ] {
            assert!(low_power_igpu(name), "{name}");
            let s = QualitySettings::auto(Quality::High, name);
            assert_eq!(s.shadow, crate::shadow::SHADOW_SIZE_LOW, "{name}");
            assert_eq!(
                s,
                QualitySettings {
                    shadow: crate::shadow::SHADOW_SIZE_LOW,
                    ssao: false,
                    ..QualitySettings::of(Quality::High)
                },
                "only the shadow map and the contact shadows change"
            );
        }
        for name in [
            "Apple M4 Pro",
            "Intel(R) Iris(R) Xe Graphics",
            "AMD Radeon RX 7600",
            "V3D 7.1",
            "llvmpipe (LLVM 20.1.2, 128 bits)",
        ] {
            assert!(!low_power_igpu(name), "{name}");
            assert_eq!(
                QualitySettings::auto(Quality::High, name),
                QualitySettings::of(Quality::High)
            );
        }
        // the lower levels stay as they are
        assert_eq!(
            QualitySettings::auto(Quality::Medium, "Intel(R) HD Graphics 500 (APL 2)"),
            QualitySettings::of(Quality::Medium)
        );
    }

    #[test]
    fn presets_match_the_table() {
        let q = |msaa, shadow, scale, cones, backdrop_blur, lamp_lights| QualitySettings {
            msaa,
            shadow,
            scale,
            cones,
            backdrop_blur,
            ssao: false,
            pcf_taps: 9,
            lamp_lights,
            edge_glow: false,
            xray: true,
        };
        assert_eq!(
            QualitySettings::of(Quality::Low),
            QualitySettings {
                xray: false,
                ..q(1, 1024, 0.75, false, false, 8)
            }
        );
        assert_eq!(
            QualitySettings::of(Quality::Medium),
            q(4, 1024, 1.0, true, false, 8)
        );
        assert_eq!(
            QualitySettings::of(Quality::High),
            QualitySettings {
                ssao: true,
                ..q(4, 2048, 1.0, true, true, 32)
            }
        );
        assert_eq!(QualitySettings::of(Quality::Ultra).lamp_lights, 32);
    }

    /// L3 (ADR 0052): contact shadows at High and Ultra, off at Low and Medium.
    #[test]
    fn contact_shadows_at_high_and_ultra_only() {
        assert!(QualitySettings::of(Quality::High).ssao);
        assert!(QualitySettings::of(Quality::Ultra).ssao);
        assert!(QualitySettings::of(Quality::Auto).ssao);
        assert!(!QualitySettings::of(Quality::Medium).ssao);
        assert!(!QualitySettings::of(Quality::Low).ssao);
    }

    /// Themes v3 (P10.4.3; owner at the P10.5.1 preview, ADR 0056 addendum 2): the edge
    /// glow only at Ultra.
    #[test]
    fn edge_glow_only_at_ultra() {
        assert!(!QualitySettings::of(Quality::High).edge_glow);
        assert!(!QualitySettings::of(Quality::Auto).edge_glow);
        assert!(QualitySettings::of(Quality::Ultra).edge_glow);
        assert!(!QualitySettings::of(Quality::Medium).edge_glow);
        assert!(!QualitySettings::of(Quality::Low).edge_glow);
    }

    /// ADR 0064: the x-ray pass everywhere but Low.
    #[test]
    fn xray_off_at_low() {
        assert!(!QualitySettings::of(Quality::Low).xray);
        for q in [
            Quality::Medium,
            Quality::High,
            Quality::Ultra,
            Quality::Auto,
        ] {
            assert!(QualitySettings::of(q).xray, "{q:?}");
        }
    }

    /// P8.2.2: backdrop blur is enabled only at High quality.
    #[test]
    fn high_quality_enables_blur_medium_disables() {
        assert!(QualitySettings::of(Quality::High).backdrop_blur);
        assert!(!QualitySettings::of(Quality::Medium).backdrop_blur);
        assert!(!QualitySettings::of(Quality::Low).backdrop_blur);
    }

    #[test]
    fn auto_picks_low_on_gl_and_v3d() {
        use wgpu::Backend::{Gl, Metal, Vulkan};
        assert_eq!(auto_level(Gl, "anything"), Quality::Low);
        assert_eq!(auto_level(Vulkan, "V3D 7.1"), Quality::Low);
        assert_eq!(auto_level(Vulkan, "Intel(R) Graphics"), Quality::High);
        assert_eq!(auto_level(Metal, "Apple M4 Pro"), Quality::High);
    }

    #[test]
    fn levels_step_down_and_parse() {
        assert_eq!(Quality::High.step_down(), Quality::Medium);
        assert_eq!(Quality::Medium.step_down(), Quality::Low);
        assert_eq!(Quality::Low.step_down(), Quality::Low);
        for q in [
            Quality::Low,
            Quality::Medium,
            Quality::High,
            Quality::Ultra,
            Quality::Auto,
        ] {
            assert_eq!(Quality::parse(q.as_str()), Some(q));
        }
        assert_eq!(Quality::parse("extreme"), None);
        assert_eq!(Quality::default(), Quality::Auto);
    }
}
