//! Raspberry Pi GPU limits. Every device is created with limits capped to these, so a
//! feature that works on the Mac or ZimaBoard also fits the Pi (CLAUDE.md, SPEC §8.4).

/// Largest texture floorlight creates from content (artwork, heatmap field, shadow map,
/// glyph atlases). Window-sized render targets may be larger, up to
/// [`MAX_SURFACE_DIMENSION`] (ADR 0035).
pub const MAX_ASSET_TEXTURE: u32 = 2048;

/// Largest 2D texture dimension the device is created with: the V3D 4.2 / 7.1 value in
/// Mesa (`v3d`, `v3dv`), so a 2560 × 1440 surface fits. Unverified on Pi hardware.
pub const MAX_SURFACE_DIMENSION: u32 = 4096;

/// WebGPU downlevel defaults (15 inter-stage variables, 16 KiB uniform buffers, 4 storage
/// buffers per stage, 4 colour attachments), with the 2D texture size raised to
/// [`MAX_SURFACE_DIMENSION`] for window-sized targets (ADR 0035).
pub fn pi_limits() -> wgpu::Limits {
    wgpu::Limits {
        max_texture_dimension_2d: MAX_SURFACE_DIMENSION,
        ..wgpu::Limits::downlevel_defaults()
    }
}

/// The surface size to configure for a window of `size` physical pixels: unchanged when
/// it fits `max` (the device's `max_texture_dimension_2d`), else scaled down uniformly so
/// the larger side equals `max`. The compositor stretches it to the window.
pub fn fit_surface(size: (u32, u32), max: u32) -> (u32, u32) {
    let (w, h) = size;
    let longest = w.max(h);
    if longest <= max || longest == 0 {
        return size;
    }
    let scale = |v: u32| ((u64::from(v) * u64::from(max)) / u64::from(longest)).max(1) as u32;
    (scale(w), scale(h))
}

/// Field-wise the worse of the adapter's limits and [`pi_limits`]: the minimum of every
/// `max_*` limit and the maximum of every `min_*_alignment`.
pub fn cap_limits(adapter: &wgpu::Limits) -> wgpu::Limits {
    pi_limits().or_worse_values_from(adapter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_limits_values() {
        let l = pi_limits();
        assert_eq!(l.max_texture_dimension_2d, 4096);
        assert_eq!(l.max_texture_dimension_1d, 2048);
        assert_eq!(l.max_inter_stage_shader_variables, 15);
        assert_eq!(MAX_ASSET_TEXTURE, 2048);
    }

    #[test]
    fn spec_resolutions_fit_the_surface_limit() {
        for size in [(800, 480), (1920, 1080), (2560, 1440), (1440, 2560)] {
            assert_eq!(fit_surface(size, MAX_SURFACE_DIMENSION), size);
        }
    }

    #[test]
    fn oversized_surface_keeps_aspect() {
        assert_eq!(fit_surface((5120, 2880), 4096), (4096, 2304));
        assert_eq!(fit_surface((2560, 1600), 2048), (2048, 1280));
        assert_eq!(fit_surface((1, 9000), 4096), (1, 4096));
        assert_eq!(fit_surface((0, 0), 4096), (0, 0));
    }

    #[test]
    fn cap_limits_takes_minimum() {
        let big = wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..wgpu::Limits::default()
        };
        assert_eq!(cap_limits(&big).max_texture_dimension_2d, 4096);
        let small = wgpu::Limits {
            max_texture_dimension_2d: 1024,
            ..wgpu::Limits::default()
        };
        assert_eq!(cap_limits(&small).max_texture_dimension_2d, 1024);
    }

    #[test]
    fn cap_limits_takes_maximum_of_alignments() {
        let strict = wgpu::Limits {
            min_uniform_buffer_offset_alignment: 512,
            ..wgpu::Limits::default()
        };
        assert_eq!(cap_limits(&strict).min_uniform_buffer_offset_alignment, 512);
        let lax = wgpu::Limits {
            min_uniform_buffer_offset_alignment: 64,
            ..wgpu::Limits::default()
        };
        assert_eq!(
            cap_limits(&lax).min_uniform_buffer_offset_alignment,
            pi_limits().min_uniform_buffer_offset_alignment.max(64)
        );
    }

    #[test]
    fn capped_limits_are_allowed_by_both() {
        let adapter = wgpu::Limits::default();
        let capped = cap_limits(&adapter);
        assert!(capped.check_limits(&adapter));
        assert!(capped.check_limits(&pi_limits()));
    }

    /// P2.3.1: the wall and edge vertex shaders read the slot texture.
    #[test]
    fn pi_limits_allow_a_vertex_texture() {
        assert!(pi_limits().max_sampled_textures_per_shader_stage >= 1);
        assert!(
            pi_limits().max_texture_dimension_2d >= 256,
            "a 256-wide slot row fits"
        );
    }
}
