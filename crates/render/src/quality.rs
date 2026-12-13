//! Quality presets (P5.3.2): MSAA, shadow map size, render scale and spot cones per
//! device; High adds contact shadows (half-resolution SSAO, ADR 0052); Ultra adds
//! supersampling, soft shadows and the wide edge glow (ADR 0045, 0056); smooth edges are on
//! at every level since ADR 0064, the edge halo of glowing themes since ADR 0077.

/// A device's quality level. `Auto` is resolved to `Low`, `Mobile` or `High` before use.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality {
    Low,
    /// Phones and tablets (ADR 0065): effective DPR at most 1.5, MSAA only on WebGPU, no
    /// contact shadows, no blur, no cones, 1024² shadows with 4 taps, 8 lamp lights, low
    /// LOD. Auto's level on touch devices.
    Mobile,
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
    /// Shadow PCF taps: 4 (2 × 2, Mobile), 9 (3 × 3) or 16 (Ultra).
    pub pcf_taps: u32,
    /// At most this many lamp lights at once (L2, ADR 0052): 8 at Low and Medium, 32 at
    /// High and Ultra.
    pub lamp_lights: u32,
    /// The theme's wide edge glow, one more draw (Ultra only, ADR 0056 addendum 2).
    pub edge_glow: bool,
    /// The theme's edge halo: a narrow soft glow drawn inside the edge pass, no extra
    /// draw (every level, ADR 0077). Only themes with `edge_glow > 0` show it.
    pub edge_halo: bool,
    /// The x-ray pass: wall outlines and lamp symbols faintly through what hides them
    /// (one extra draw; off at Low and Mobile, ADR 0064).
    pub xray: bool,
    /// The scale stays at most `max_dpr / pixels_per_point`, so the scene is drawn at an
    /// effective DPR of at most this ([`Self::for_display`]; Mobile and Low: 1.5, ADR 0065).
    pub max_dpr: Option<f32>,
    /// The low level of detail of the part shapes (Low and Mobile).
    pub low_lod: bool,
    /// MSAA also on the GL backend (WebGL2); off for Mobile, whose phones pay most for it
    /// there (ADR 0065).
    pub msaa_on_gl: bool,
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
                edge_halo: true,
                xray: false,
                max_dpr: Some(MOBILE_MAX_DPR),
                low_lod: true,
                msaa_on_gl: true,
            },
            Quality::Mobile => Self {
                msaa: 4,
                shadow: crate::shadow::SHADOW_SIZE_LOW,
                scale: 1.0,
                cones: false,
                backdrop_blur: false,
                ssao: false,
                pcf_taps: 4,
                lamp_lights: 8,
                edge_glow: false,
                edge_halo: true,
                xray: false,
                max_dpr: Some(MOBILE_MAX_DPR),
                low_lod: true,
                msaa_on_gl: false,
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
                edge_halo: true,
                xray: true,
                max_dpr: None,
                low_lod: false,
                msaa_on_gl: true,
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
                edge_halo: true,
                xray: true,
                max_dpr: None,
                low_lod: false,
                msaa_on_gl: true,
            },
            Quality::Ultra => Self {
                scale: 1.5,
                pcf_taps: 16,
                edge_glow: true,
                ..Self::of(Quality::High)
            },
        }
    }

    /// Adapts the scale to the display: 1.25 instead of 1.5 at a scale factor of 2 or
    /// more, where the pixels are dense already (ADR 0045); at most `max_dpr /
    /// pixels_per_point` where the level caps the effective DPR (ADR 0065).
    pub fn for_display(mut self, pixels_per_point: f32) -> Self {
        if self.scale > 1.0 && pixels_per_point >= 2.0 {
            self.scale = 1.25;
        }
        if let Some(max) = self.max_dpr
            && pixels_per_point > 0.0
        {
            self.scale = self.scale.min(max / pixels_per_point);
        }
        self
    }

    /// The dynamic resolution below Low (ADR 0065): the scale times `factor`
    /// (0.5…1.0).
    pub fn with_resolution(mut self, factor: f32) -> Self {
        self.scale *= factor.clamp(MIN_RESOLUTION, 1.0);
        self
    }
}

/// The effective DPR the Mobile and Low levels draw at, at most (ADR 0065).
pub const MOBILE_MAX_DPR: f32 = 1.5;
/// The lowest dynamic resolution factor below Low (ADR 0065).
pub const MIN_RESOLUTION: f32 = 0.5;

/// Whether a device gets the Mobile tier (ADR 0065): a coarse primary pointer, touch
/// points, and a short screen side below 900 CSS pixels (phones and small tablets).
pub fn touch_tier(coarse_pointer: bool, max_touch_points: u32, short_side_css: f32) -> bool {
    coarse_pointer && max_touch_points > 0 && short_side_css < 900.0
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
/// (Raspberry Pi); Mobile on a touch device ([`touch_tier`], ADR 0065: never High there);
/// High otherwise.
pub fn auto_level(backend: wgpu::Backend, adapter_name: &str, touch: bool) -> Quality {
    if backend == wgpu::Backend::Gl || adapter_name.to_ascii_uppercase().contains("V3D") {
        Quality::Low
    } else if touch {
        Quality::Mobile
    } else {
        Quality::High
    }
}

/// The highest level Auto may climb to on its own (ADR 0076): High everywhere (Ultra is
/// never picked by Auto), except on the Pi's V3D, which stays at its start.
pub fn auto_ceiling(adapter_name: &str) -> Quality {
    if adapter_name.to_ascii_uppercase().contains("V3D") {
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
            Self::Medium => Self::Mobile,
            Self::Mobile | Self::Low => Self::Low,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Mobile => "mobile",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
            Self::Auto => "auto",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "low" => Some(Self::Low),
            "mobile" => Some(Self::Mobile),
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
                assert_ne!(auto_level(backend, name, false), Quality::Ultra);
                assert_ne!(auto_level(backend, name, true), Quality::Ultra);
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
            edge_halo: true,
            xray: true,
            max_dpr: None,
            low_lod: false,
            msaa_on_gl: true,
        };
        assert_eq!(
            QualitySettings::of(Quality::Low),
            QualitySettings {
                xray: false,
                max_dpr: Some(1.5),
                low_lod: true,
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

    /// ADR 0077: the cheap edge halo at every level, phones and Low included.
    #[test]
    fn edge_halo_at_every_level() {
        for q in [
            Quality::Low,
            Quality::Mobile,
            Quality::Medium,
            Quality::High,
            Quality::Ultra,
            Quality::Auto,
        ] {
            assert!(QualitySettings::of(q).edge_halo, "{q:?}");
        }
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

    /// ADR 0065: the Mobile tier.
    #[test]
    fn mobile_preset_values() {
        let m = QualitySettings::of(Quality::Mobile);
        assert_eq!(
            (m.msaa, m.shadow, m.pcf_taps, m.lamp_lights),
            (4, 1024, 4, 8)
        );
        assert!(!m.ssao && !m.backdrop_blur && !m.cones && !m.xray && !m.edge_glow);
        assert!(m.low_lod && !m.msaa_on_gl);
        assert_eq!(m.max_dpr, Some(MOBILE_MAX_DPR));
        assert_eq!(Quality::parse("mobile"), Some(Quality::Mobile));
    }

    /// ADR 0065: Mobile and Low draw at an effective DPR of at most 1.5; desktop levels keep
    /// their scale.
    #[test]
    fn mobile_caps_effective_dpr() {
        let m = QualitySettings::of(Quality::Mobile);
        assert!((m.for_display(3.0).scale - 0.5).abs() < 1e-6, "DPR 3 phone");
        assert!((m.for_display(2.0).scale - 0.75).abs() < 1e-6);
        assert_eq!(m.for_display(1.0).scale, 1.0, "never above 1");
        let low = QualitySettings::of(Quality::Low);
        assert!((low.for_display(3.0).scale - 0.5).abs() < 1e-6);
        assert_eq!(low.for_display(2.0).scale, 0.75, "desktop Low as before");
        assert_eq!(
            QualitySettings::of(Quality::High).for_display(3.0).scale,
            1.0
        );
        // the dynamic resolution below Low, clamped to 0.5…1
        assert!((low.with_resolution(0.5).scale - 0.375).abs() < 1e-6);
        assert!((low.with_resolution(0.1).scale - 0.375).abs() < 1e-6);
        assert_eq!(low.with_resolution(2.0).scale, 0.75);
    }

    /// ADR 0076: Auto may climb to High (never Ultra); the Pi stays where it starts.
    #[test]
    fn auto_ceiling_is_high_except_on_the_pi() {
        assert_eq!(auto_ceiling(""), Quality::High);
        assert_eq!(auto_ceiling("Apple A17 Pro GPU"), Quality::High);
        assert_eq!(auto_ceiling("V3D 7.1.10.2"), Quality::Low);
    }

    /// ADR 0065: Auto starts touch devices at Mobile and never at High.
    #[test]
    fn auto_never_picks_high_on_touch() {
        use wgpu::Backend::{BrowserWebGpu, Gl, Metal};
        assert_eq!(auto_level(BrowserWebGpu, "", true), Quality::Mobile);
        assert_eq!(
            auto_level(Metal, "Apple A17 Pro GPU", true),
            Quality::Mobile
        );
        assert_eq!(auto_level(Gl, "", true), Quality::Low);
        assert_eq!(auto_level(BrowserWebGpu, "", false), Quality::High);
    }

    #[test]
    fn touch_tier_detection() {
        assert!(touch_tier(true, 5, 390.0), "a phone");
        assert!(touch_tier(true, 5, 820.0), "a small tablet");
        assert!(
            !touch_tier(true, 5, 1024.0),
            "a large tablet keeps the desktop tiers"
        );
        assert!(
            !touch_tier(false, 10, 800.0),
            "a touch laptop: fine primary pointer"
        );
        assert!(!touch_tier(true, 0, 400.0), "no touch points");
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
        assert_eq!(auto_level(Gl, "anything", false), Quality::Low);
        assert_eq!(auto_level(Vulkan, "V3D 7.1", false), Quality::Low);
        assert_eq!(
            auto_level(Vulkan, "Intel(R) Graphics", false),
            Quality::High
        );
        assert_eq!(auto_level(Metal, "Apple M4 Pro", false), Quality::High);
    }

    #[test]
    fn levels_step_down_and_parse() {
        assert_eq!(Quality::High.step_down(), Quality::Medium);
        assert_eq!(Quality::Medium.step_down(), Quality::Mobile);
        assert_eq!(Quality::Mobile.step_down(), Quality::Low);
        assert_eq!(Quality::Low.step_down(), Quality::Low);
        for q in [
            Quality::Low,
            Quality::Mobile,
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
