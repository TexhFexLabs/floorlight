//! Dual-Kawase backdrop blur chain (P8.2.2, ADR 0042, plan decision D13).
//!
//! Downsamples the cached 3D scene ½ → ¼ → ⅛ and upsamples ⅛ → ¼ into the quarter-size
//! output texture, which egui samples behind glass panels. Runs only after a 3D scene
//! render, never on UI-only frames, and allocates nothing per frame.

use crate::gpu::GpuContext;
use crate::mem::{TrackedBuffer, TrackedTexture};

/// Filter radius offset in source texels (tuned to match the mockups' ~16–24 px CSS blur).
const DOWN_OFFSET: f32 = 1.5;
const UP_OFFSET: f32 = 1.5;

/// Computes the (half, quarter, eighth) pyramid sizes for a scene texture of `src_size`,
/// clamped to `1..=max_dim` (ADR 0035).
pub fn pyramid_sizes(src_size: (u32, u32), max_dim: u32) -> [(u32, u32); 3] {
    let cap = max_dim.max(1);
    let halve = |(w, h): (u32, u32)| ((w / 2).clamp(1, cap), (h / 2).clamp(1, cap));
    let half = halve((src_size.0.min(cap), src_size.1.min(cap)));
    let quarter = halve(half);
    let eighth = halve(quarter);
    [half, quarter, eighth]
}

struct BlurLevel {
    texture: TrackedTexture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

struct PassStep {
    _params: TrackedBuffer,
    bind_group: wgpu::BindGroup,
}

/// Dual-Kawase blur pyramid (`½ → ¼ → ⅛ → ¼`) over a cached scene texture.
pub struct BlurChain {
    format: wgpu::TextureFormat,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    down_pipeline: wgpu::RenderPipeline,
    up_pipeline: wgpu::RenderPipeline,
    half: BlurLevel,
    quarter: BlurLevel,
    eighth: BlurLevel,
    /// Pre-built per-pass uniform buffers and bind groups (zero allocation in `record`).
    down_src: PassStep,
    down_half: PassStep,
    down_quarter: PassStep,
    up_eighth: PassStep,
    runs: u64,
}

fn make_level(
    gpu: &GpuContext,
    label: &str,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    copy_src: bool,
) -> BlurLevel {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    if copy_src {
        usage |= wgpu::TextureUsages::COPY_SRC;
    }
    let texture = TrackedTexture::new(
        &gpu.device,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        },
        &gpu.mem,
    );
    let view = texture.texture.create_view(&Default::default());
    BlurLevel {
        texture,
        view,
        size,
    }
}

fn make_step(
    gpu: &GpuContext,
    bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    src_view: &wgpu::TextureView,
    src_size: (u32, u32),
    offset: f32,
    label: &str,
) -> PassStep {
    let params = [
        1.0 / src_size.0.max(1) as f32,
        1.0 / src_size.1.max(1) as f32,
        offset,
        0.0f32,
    ];
    let buf = TrackedBuffer::with_data(
        &gpu.device,
        label,
        wgpu::BufferUsages::UNIFORM,
        bytemuck::bytes_of(&params),
        &gpu.mem,
    );
    let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: buf.buffer.as_entire_binding(),
            },
        ],
    });
    PassStep {
        _params: buf,
        bind_group,
    }
}

fn kawase_pipeline(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    entry: &str,
    label: &str,
) -> wgpu::RenderPipeline {
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

fn run_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    label: &str,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

impl BlurChain {
    /// Creates the blur pipelines and pyramid textures for a scene of `src_size`.
    pub fn new(
        gpu: &GpuContext,
        format: wgpu::TextureFormat,
        src_size: (u32, u32),
        src: &wgpu::TextureView,
    ) -> Self {
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("kawase"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("kawase"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("kawase"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/kawase.wgsl").into()),
            });
        let down_pipeline =
            kawase_pipeline(gpu, &layout, &module, format, "fs_down", "kawase down");
        let up_pipeline = kawase_pipeline(gpu, &layout, &module, format, "fs_up", "kawase up");
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kawase"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (half, quarter, eighth, down_src, down_half, down_quarter, up_eighth) =
            Self::build_levels(gpu, format, &bgl, &sampler, src_size, src);
        Self {
            format,
            bgl,
            sampler,
            down_pipeline,
            up_pipeline,
            half,
            quarter,
            eighth,
            down_src,
            down_half,
            down_quarter,
            up_eighth,
            runs: 0,
        }
    }

    fn build_levels(
        gpu: &GpuContext,
        format: wgpu::TextureFormat,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        src_size: (u32, u32),
        src: &wgpu::TextureView,
    ) -> (
        BlurLevel,
        BlurLevel,
        BlurLevel,
        PassStep,
        PassStep,
        PassStep,
        PassStep,
    ) {
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let [s_half, s_quarter, s_eighth] = pyramid_sizes(src_size, max_dim);
        let half = make_level(gpu, "blur half", format, s_half, false);
        let quarter = make_level(gpu, "blur quarter", format, s_quarter, true);
        let eighth = make_level(gpu, "blur eighth", format, s_eighth, false);
        let down_src = make_step(
            gpu,
            bgl,
            sampler,
            src,
            src_size,
            DOWN_OFFSET,
            "blur src->half",
        );
        let down_half = make_step(
            gpu,
            bgl,
            sampler,
            &half.view,
            half.size,
            DOWN_OFFSET,
            "blur half->quarter",
        );
        let down_quarter = make_step(
            gpu,
            bgl,
            sampler,
            &quarter.view,
            quarter.size,
            DOWN_OFFSET,
            "blur quarter->eighth",
        );
        let up_eighth = make_step(
            gpu,
            bgl,
            sampler,
            &eighth.view,
            eighth.size,
            UP_OFFSET,
            "blur eighth->quarter",
        );
        (
            half,
            quarter,
            eighth,
            down_src,
            down_half,
            down_quarter,
            up_eighth,
        )
    }

    /// Rebuilds the pyramid textures and bind groups for a new scene texture or size.
    pub fn resize(&mut self, gpu: &GpuContext, src_size: (u32, u32), src: &wgpu::TextureView) {
        (
            self.half,
            self.quarter,
            self.eighth,
            self.down_src,
            self.down_half,
            self.down_quarter,
            self.up_eighth,
        ) = Self::build_levels(gpu, self.format, &self.bgl, &self.sampler, src_size, src);
    }

    /// Records the 4-pass dual-Kawase blur (`src → ½ → ¼ → ⅛ → ¼`). Zero allocation.
    pub fn record(&mut self, encoder: &mut wgpu::CommandEncoder) {
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_src.bind_group,
            &self.half.view,
            "blur down 1/2",
        );
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_half.bind_group,
            &self.quarter.view,
            "blur down 1/4",
        );
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_quarter.bind_group,
            &self.eighth.view,
            "blur down 1/8",
        );
        run_pass(
            encoder,
            &self.up_pipeline,
            &self.up_eighth.bind_group,
            &self.quarter.view,
            "blur up 1/4",
        );
        self.runs += 1;
    }

    /// The ¼-size blurred backdrop view (registered with egui).
    pub fn view(&self) -> &wgpu::TextureView {
        &self.quarter.view
    }

    /// The ¼-size blurred backdrop texture (tests and readback).
    pub fn texture(&self) -> &wgpu::Texture {
        &self.quarter.texture.texture
    }

    /// The ¼-size output dimensions.
    pub fn size(&self) -> (u32, u32) {
        self.quarter.size
    }

    /// The `(half, quarter, eighth)` dimensions of the pyramid.
    pub fn level_sizes(&self) -> [(u32, u32); 3] {
        [self.half.size, self.quarter.size, self.eighth.size]
    }

    /// How often [`Self::record`] ran.
    pub fn runs(&self) -> u64 {
        self.runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyramid_sizes_clamp_and_halve() {
        assert_eq!(
            pyramid_sizes((1920, 1080), 4096),
            [(960, 540), (480, 270), (240, 135)]
        );
        assert_eq!(
            pyramid_sizes((5120, 2880), 4096),
            [(2048, 1440), (1024, 720), (512, 360)]
        );
        assert_eq!(pyramid_sizes((2, 2), 4096), [(1, 1), (1, 1), (1, 1)]);
    }
}
