//! Screen-space ambient occlusion: the contact shadows of quality High and Ultra (ADR 0045,
//! P8.9.6, plan decision D33; at High since ADR 0052, L3).
//!
//! After the scene pass: a half-resolution AO term from the multisampled scene depth (8
//! samples in a normal-oriented hemisphere, rotated per pixel), a 4 × 4 bilateral blur
//! (taps across a depth jump are left out, so no halo bleeds over object edges), and a
//! full-screen multiply onto the resolved scene colour. It runs only on scene frames, so
//! the scene cache (ADR 0042) keeps UI-only frames cheap. Deviation from D33: a post-pass
//! multiply instead of sampling the AO in the wall and block shaders, which would need a
//! depth pre-pass; it darkens the edges and glow under it too, which reads the same.
//! Allocation-free per frame: the bind groups are rebuilt only on resize.

use glam::{Mat4, Vec3};

use crate::gpu::GpuContext;
use crate::mem::{TrackedBuffer, TrackedTexture};

/// Sample radius in metres.
pub const RADIUS_M: f32 = 0.45;
/// Distance bias in metres (against self-occlusion).
pub const BIAS_M: f32 = 0.03;
/// How dark full occlusion gets (1 = black).
pub const STRENGTH: f32 = 0.9;

/// AO in red, the eye distance (m) in green for the bilateral blur.
const AO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The AO texture size for a scene depth of `size`: half, at least 1 × 1.
pub fn ao_size(size: (u32, u32)) -> (u32, u32) {
    ((size.0 / 2).max(1), (size.1 / 2).max(1))
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsaoUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    params: [f32; 4],
    size: [f32; 4],
}

struct Targets {
    _ao: TrackedTexture,
    _blurred: TrackedTexture,
    ao_view: wgpu::TextureView,
    blurred_view: wgpu::TextureView,
    ao_group: wgpu::BindGroup,
    blur_group: wgpu::BindGroup,
    composite_group: wgpu::BindGroup,
    size: (u32, u32),
    depth_size: (u32, u32),
}

/// The SSAO passes and their half-size targets.
pub struct SsaoPass {
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: TrackedBuffer,
    ao_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    targets: Targets,
    runs: u64,
}

fn texture(gpu: &GpuContext, label: &str, size: (u32, u32)) -> (TrackedTexture, wgpu::TextureView) {
    let t = TrackedTexture::new(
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
            format: AO_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        &gpu.mem,
    );
    let v = t.texture.create_view(&Default::default());
    (t, v)
}

fn pipeline(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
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
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

/// Colour × AO, alpha kept.
const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

impl SsaoPass {
    /// The passes for a scene colour target of `color_format` with a multisampled depth
    /// view `depth` of `depth_size`.
    pub fn new(
        gpu: &GpuContext,
        color_format: wgpu::TextureFormat,
        depth: &wgpu::TextureView,
        depth_size: (u32, u32),
    ) -> Self {
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ssao"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: true,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ssao"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("ssao"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ssao.wgsl").into()),
            });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ssao"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = TrackedBuffer::with_data(
            &gpu.device,
            "ssao",
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            bytemuck::bytes_of(&SsaoUniform::zeroed()),
            &gpu.mem,
        );
        let ao_pipeline = pipeline(gpu, &layout, &module, "fs_ao", AO_FORMAT, None);
        let blur_pipeline = pipeline(gpu, &layout, &module, "fs_blur", AO_FORMAT, None);
        let composite_pipeline = pipeline(
            gpu,
            &layout,
            &module,
            "fs_composite",
            color_format,
            Some(MULTIPLY),
        );
        let targets = Self::make_targets(gpu, &bgl, &sampler, &uniform, depth, depth_size);
        Self {
            bgl,
            sampler,
            uniform,
            ao_pipeline,
            blur_pipeline,
            composite_pipeline,
            targets,
            runs: 0,
        }
    }

    fn make_targets(
        gpu: &GpuContext,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        uniform: &TrackedBuffer,
        depth: &wgpu::TextureView,
        depth_size: (u32, u32),
    ) -> Targets {
        let size = ao_size(depth_size);
        let (ao, ao_view) = texture(gpu, "ssao ao", size);
        let (blurred, blurred_view) = texture(gpu, "ssao blurred", size);
        let group = |label: &str, src: &wgpu::TextureView| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        // the AO pass reads only the depth; its texture slot holds the blurred target,
        // which it does not write
        let ao_group = group("ssao ao", &blurred_view);
        let blur_group = group("ssao blur", &ao_view);
        let composite_group = group("ssao composite", &blurred_view);
        Targets {
            _ao: ao,
            _blurred: blurred,
            ao_view,
            blurred_view,
            ao_group,
            blur_group,
            composite_group,
            size,
            depth_size,
        }
    }

    /// Follows a new depth target (resize, quality change).
    pub fn resize(&mut self, gpu: &GpuContext, depth: &wgpu::TextureView, depth_size: (u32, u32)) {
        self.targets = Self::make_targets(
            gpu,
            &self.bgl,
            &self.sampler,
            &self.uniform,
            depth,
            depth_size,
        );
    }

    /// The AO texture size.
    pub fn size(&self) -> (u32, u32) {
        self.targets.size
    }

    /// How often the passes ran.
    pub fn runs(&self) -> u64 {
        self.runs
    }

    /// Records AO, blur and the multiply onto `scene` (the resolved scene colour) for the
    /// camera `view_proj` seen from `eye`.
    pub fn record(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::TextureView,
        view_proj: Mat4,
        eye: Vec3,
    ) {
        let (dw, dh) = self.targets.depth_size;
        let (aw, ah) = self.targets.size;
        let u = SsaoUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            params: [RADIUS_M, BIAS_M, STRENGTH, 0.0],
            size: [dw as f32, dh as f32, aw as f32, ah as f32],
        };
        gpu.queue
            .write_buffer(&self.uniform.buffer, 0, bytemuck::bytes_of(&u));
        let t = &self.targets;
        for (label, view, pipeline, group, load) in [
            (
                "ssao ao",
                &t.ao_view,
                &self.ao_pipeline,
                &t.ao_group,
                wgpu::LoadOp::Clear(wgpu::Color::WHITE),
            ),
            (
                "ssao blur",
                &t.blurred_view,
                &self.blur_pipeline,
                &t.blur_group,
                wgpu::LoadOp::Clear(wgpu::Color::WHITE),
            ),
            (
                "ssao composite",
                scene,
                &self.composite_pipeline,
                &t.composite_group,
                wgpu::LoadOp::Load,
            ),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.runs += 1;
    }
}

use bytemuck::Zeroable;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ao_is_half_size() {
        assert_eq!(ao_size((3600, 2250)), (1800, 1125));
        assert_eq!(ao_size((1, 1)), (1, 1));
    }
}
