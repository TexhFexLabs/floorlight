//! Raspberry Pi GPU limits. Every device is created with limits capped to these, so a
//! feature that works on the Mac or ZimaBoard also fits the Pi (CLAUDE.md, SPEC §8.4).

/// WebGPU downlevel defaults: 2048 max texture size, 15 inter-stage variables, 16 KiB
/// uniform buffers, 4 storage buffers per stage, 4 colour attachments.
pub fn pi_limits() -> wgpu::Limits {
    wgpu::Limits::downlevel_defaults()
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
        assert_eq!(l.max_texture_dimension_2d, 2048);
        assert_eq!(l.max_inter_stage_shader_variables, 15);
    }

    #[test]
    fn cap_limits_takes_minimum() {
        let big = wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..wgpu::Limits::default()
        };
        assert_eq!(cap_limits(&big).max_texture_dimension_2d, 2048);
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
}
