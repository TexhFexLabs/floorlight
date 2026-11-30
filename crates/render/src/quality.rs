//! Quality presets (P5.3.2): MSAA, shadow map size, render scale and spot cones per
//! device.

/// A device's quality level. `Auto` is resolved to `Low` or `High` before use.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality {
    Low,
    Medium,
    High,
    #[default]
    Auto,
}

/// What a level turns on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct QualitySettings {
    /// 1 or 4 (lowered to 1 where the adapter cannot do 4).
    pub msaa: u32,
    /// Shadow map size (1024 or 2048).
    pub shadow: u32,
    /// Scene render scale (0.75–1.0); the scene is drawn smaller and stretched.
    pub scale: f32,
    /// Draw spot cones.
    pub cones: bool,
    /// Dual-Kawase backdrop blur behind glass panels (High only, ADR 0042, P8.2.2).
    pub backdrop_blur: bool,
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
            },
            Quality::Medium => Self {
                msaa: 4,
                shadow: crate::shadow::SHADOW_SIZE_LOW,
                scale: 1.0,
                cones: true,
                backdrop_blur: false,
            },
            Quality::High | Quality::Auto => Self {
                msaa: 4,
                shadow: crate::shadow::SHADOW_SIZE_HIGH,
                scale: 1.0,
                cones: true,
                backdrop_blur: true,
            },
        }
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
            Self::High | Self::Auto => Self::Medium,
            Self::Medium | Self::Low => Self::Low,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Auto => "auto",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_the_table() {
        let q = |msaa, shadow, scale, cones, backdrop_blur| QualitySettings {
            msaa,
            shadow,
            scale,
            cones,
            backdrop_blur,
        };
        assert_eq!(
            QualitySettings::of(Quality::Low),
            q(1, 1024, 0.75, false, false)
        );
        assert_eq!(
            QualitySettings::of(Quality::Medium),
            q(4, 1024, 1.0, true, false)
        );
        assert_eq!(
            QualitySettings::of(Quality::High),
            q(4, 2048, 1.0, true, true)
        );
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
        for q in [Quality::Low, Quality::Medium, Quality::High, Quality::Auto] {
            assert_eq!(Quality::parse(q.as_str()), Some(q));
        }
        assert_eq!(Quality::parse("ultra"), None);
        assert_eq!(Quality::default(), Quality::Auto);
    }
}
