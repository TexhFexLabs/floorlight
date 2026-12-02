//! Ground grid pipeline (P8.2.3, plan decision D15): one world-space quad on the active
//! floor's elevation drawing 1 m lines in `line2`-equivalent alpha with `smoothstep` AA
//! and a radial fade from the house centre.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::gpu::{DEPTH_FORMAT, GpuContext};
use crate::mem::TrackedBuffer;
use crate::scene::Palette;

/// Grid line spacing in metres.
pub const GRID_SPACING_M: f32 = 1.0;
/// Outer radial fade radius as a fraction of the grid bounds radius (D15).
pub const FADE_RADIUS_RATIO: f32 = 0.7;
/// Inner radius where the radial fade begins (fraction of the outer fade radius).
pub const FADE_INNER_RATIO: f32 = 0.35;
/// `line2`-equivalent alpha on dark and light backgrounds (design spec §4.1).
pub const GRID_ALPHA_DARK: f32 = 0.13;
pub const GRID_ALPHA_LIGHT: f32 = 0.15;

/// CPU mirror of the radial fade in `grid.wgsl`: `1.0` inside `0.35 × fade_radius`,
/// smoothly dropping to `0.0` at `fade_radius = 0.7 × bounds_radius`.
pub fn radial_fade(dist: f32, bounds_radius: f32) -> f32 {
    let outer = (FADE_RADIUS_RATIO * bounds_radius).max(1e-4);
    let inner = FADE_INNER_RATIO * outer;
    if dist <= inner {
        1.0
    } else if dist >= outer {
        0.0
    } else {
        let t = (dist - inner) / (outer - inner);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

/// GPU uniform for `grid.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GridUniform {
    /// House centre (x, y), active floor elevation (z), quad half-extent (w).
    pub center_elev_half: [f32; 4],
    /// Inner fade radius (x), outer fade radius (y), spacing in m (z), unused (w).
    pub fade: [f32; 4],
    /// Line colour (rgb) and base alpha (`line2`-equivalent) in `a`.
    pub color: [f32; 4],
}

impl GridUniform {
    /// Builds the uniform for a house with `bounds`, active floor `elevation`, and `palette`.
    pub fn from_scene(bounds: (Vec3, Vec3), elevation: f32, palette: &Palette) -> Self {
        let cx = (bounds.0.x + bounds.1.x) * 0.5;
        let cy = (bounds.0.y + bounds.1.y) * 0.5;
        let hx = ((bounds.1.x - bounds.0.x) * 0.5).abs();
        let hy = ((bounds.1.y - bounds.0.y) * 0.5).abs();
        let house_r = (hx * hx + hy * hy).sqrt().max(4.0);
        // The quad extends generously past the house so the grid fades out smoothly to 0
        // at `0.7 * bounds_radius` well before the quad boundary.
        let bounds_radius = house_r * 2.2;
        let outer = FADE_RADIUS_RATIO * bounds_radius;
        let inner = FADE_INNER_RATIO * outer;
        let bg_lum = 0.2126 * palette.background[0]
            + 0.7152 * palette.background[1]
            + 0.0722 * palette.background[2];
        let alpha = if bg_lum < 0.25 {
            GRID_ALPHA_DARK
        } else {
            GRID_ALPHA_LIGHT
        };
        Self {
            center_elev_half: [cx, cy, elevation, bounds_radius],
            fade: [inner, outer, GRID_SPACING_M, 0.0],
            color: [palette.edge[0], palette.edge[1], palette.edge[2], alpha],
        }
    }
}

/// The ground grid pass (draws one quad before walls, depth test on, depth write off).
pub(crate) struct GridPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::PipelineLayout,
    uniform: TrackedBuffer,
    bind_group: wgpu::BindGroup,
    data: GridUniform,
    bounds: (Vec3, Vec3),
    elevation: f32,
}

fn grid_pipeline(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    msaa: u32,
) -> wgpu::RenderPipeline {
    let source = format!(
        "{}\n{}",
        include_str!("shaders/common.wgsl"),
        include_str!("shaders/grid.wgsl")
    );
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grid"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: msaa,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

impl GridPass {
    pub(crate) fn new(
        gpu: &GpuContext,
        globals_bgl: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        msaa: u32,
        palette: &Palette,
    ) -> Self {
        let bounds = (Vec3::ZERO, Vec3::new(10.0, 10.0, 3.0));
        let data = GridUniform::from_scene(bounds, 0.0, palette);
        let uniform = TrackedBuffer::with_data(
            &gpu.device,
            "grid",
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            bytemuck::bytes_of(&data),
            &gpu.mem,
        );
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("grid"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grid"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.buffer.as_entire_binding(),
            }],
        });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("grid"),
                bind_group_layouts: &[Some(globals_bgl), Some(&bgl)],
                immediate_size: 0,
            });
        let pipeline = grid_pipeline(gpu, &layout, format, msaa);
        Self {
            pipeline,
            layout,
            uniform,
            bind_group,
            data,
            bounds,
            elevation: 0.0,
        }
    }

    pub(crate) fn rebuild(&mut self, gpu: &GpuContext, format: wgpu::TextureFormat, msaa: u32) {
        self.pipeline = grid_pipeline(gpu, &self.layout, format, msaa);
    }

    pub(crate) fn set_scene(
        &mut self,
        gpu: &GpuContext,
        bounds: (Vec3, Vec3),
        elevation: f32,
        palette: &Palette,
    ) {
        self.bounds = bounds;
        self.elevation = elevation;
        self.write(gpu, palette);
    }

    pub(crate) fn set_elevation(&mut self, gpu: &GpuContext, elevation: f32, palette: &Palette) {
        if (elevation - self.elevation).abs() < 1e-4 {
            return;
        }
        self.elevation = elevation;
        self.write(gpu, palette);
    }

    pub(crate) fn set_palette(&mut self, gpu: &GpuContext, palette: &Palette) {
        self.write(gpu, palette);
    }

    fn write(&mut self, gpu: &GpuContext, palette: &Palette) {
        let next = GridUniform::from_scene(self.bounds, self.elevation, palette);
        if next != self.data {
            self.data = next;
            gpu.queue
                .write_buffer(&self.uniform.buffer, 0, bytemuck::bytes_of(&self.data));
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P8.2.3: radial grid fade reaches 0 at `0.7 × bounds_radius` and stays 1 near the centre.
    #[test]
    fn grid_fades_to_zero_at_radius() {
        let bounds_r = 20.0;
        let fade_r = FADE_RADIUS_RATIO * bounds_r;
        assert_eq!(radial_fade(0.0, bounds_r), 1.0);
        assert_eq!(radial_fade(fade_r * 0.35, bounds_r), 1.0);
        let mid = radial_fade(fade_r * 0.675, bounds_r);
        assert!((mid - 0.5).abs() < 1e-4, "midpoint fade {mid}");
        assert_eq!(radial_fade(fade_r, bounds_r), 0.0);
        assert_eq!(radial_fade(bounds_r, bounds_r), 0.0);
    }
}
