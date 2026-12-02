//! Dual-Kawase backdrop blur chain (P8.2.2, ADR 0042, plan decision D13).
//!
//! Downsamples the cached 3D scene ½ → ¼ → ⅛ and upsamples ⅛ → ¼ into the quarter-size
//! output texture, which egui samples behind glass panels. Since preview 5 it runs only
//! where glass is: every pass is scissored to the glass regions (plus the filter's reach),
//! and only when the scene or the regions changed. It allocates nothing per frame.

use crate::gpu::GpuContext;
use crate::mem::{TrackedBuffer, TrackedTexture};

/// Filter radius offset in source texels at 1× (tuned to match the mockups' ~16–24 px CSS
/// blur).
const DOWN_OFFSET: f32 = 1.5;
const UP_OFFSET: f32 = 1.5;

/// The filter offset at a display scale: the mockups' blur radius is in points, so a 2×
/// screen needs twice the texel offset (preview 5: Retina and the kiosk looked too sharp).
pub fn spread(pixels_per_point: f32) -> f32 {
    DOWN_OFFSET * pixels_per_point.clamp(1.0, 2.0)
}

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

/// At most this many separate glass regions; more are merged into the last one.
pub const MAX_REGIONS: usize = 16;

/// How far the four passes reach, in scene pixels per texel of filter offset: the ⅛
/// level's upsample taps are 2 offsets of eighth texels away (16 px per unit), the
/// downsamples add 1 + 2 + 4 px per unit; 32 px per unit covers it with bilinear slack
/// (48 px at 1×, 96 px at 2×).
pub const REACH_PER_OFFSET: f32 = 32.0;

/// The reach of a filter offset ([`spread`]) in scene pixels.
pub fn reach(offset: f32) -> f32 {
    REACH_PER_OFFSET * offset
}

/// The glass regions the blur must cover this frame, in window pixels (`[min_x, min_y,
/// max_x, max_y]`). Fixed capacity: no allocation per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlurRegions {
    rects: [[f32; 4]; MAX_REGIONS],
    len: usize,
}

impl BlurRegions {
    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// Adds a region; an empty one is ignored, one past [`MAX_REGIONS`] widens the last.
    pub fn push(&mut self, r: [f32; 4]) {
        if r[2] <= r[0] || r[3] <= r[1] {
            return;
        }
        if self.len < MAX_REGIONS {
            self.rects[self.len] = r;
            self.len += 1;
        } else {
            let l = &mut self.rects[MAX_REGIONS - 1];
            *l = [
                l[0].min(r[0]),
                l[1].min(r[1]),
                l[2].max(r[2]),
                l[3].max(r[3]),
            ];
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &[f32; 4]> {
        self.rects[..self.len].iter()
    }
}

/// The scissor rect (x, y, w, h) in a target of `target` size for a region given in pixels
/// of a source of `scene` size, grown by `reach` pixels; `None` when nothing is left.
pub fn level_scissor(
    region: [f32; 4],
    reach: f32,
    scene: (u32, u32),
    target: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let sx = target.0 as f32 / scene.0.max(1) as f32;
    let sy = target.1 as f32 / scene.1.max(1) as f32;
    let x0 = ((region[0] - reach) * sx)
        .floor()
        .clamp(0.0, target.0 as f32) as u32;
    let y0 = ((region[1] - reach) * sy)
        .floor()
        .clamp(0.0, target.1 as f32) as u32;
    let x1 = ((region[2] + reach) * sx)
        .ceil()
        .clamp(0.0, target.0 as f32) as u32;
    let y1 = ((region[3] + reach) * sy)
        .ceil()
        .clamp(0.0, target.1 as f32) as u32;
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

struct BlurLevel {
    texture: TrackedTexture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

struct PassStep {
    params: TrackedBuffer,
    bind_group: wgpu::BindGroup,
    src_size: (u32, u32),
}

impl PassStep {
    fn write(&self, gpu: &GpuContext, offset: f32) {
        let p = [
            1.0 / self.src_size.0.max(1) as f32,
            1.0 / self.src_size.1.max(1) as f32,
            offset,
            0.0f32,
        ];
        gpu.queue
            .write_buffer(&self.params.buffer, 0, bytemuck::bytes_of(&p));
    }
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
    /// The filter offset in source texels ([`spread`]).
    spread: f32,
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
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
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
        params: buf,
        bind_group,
        src_size,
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

/// Where a pass draws: the regions (pixels of a scene of `scene` size) grown by `reach`.
struct PassArea<'a> {
    regions: &'a BlurRegions,
    scene: (u32, u32),
    reach: f32,
}

/// One blur pass into `target`, drawn only inside the regions' scissor rects (`regions` in
/// pixels of a scene of `scene` size). Pixels outside keep their old content.
fn run_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    target: &BlurLevel,
    area: &PassArea<'_>,
    label: &str,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &target.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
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
    for r in area.regions.iter() {
        if let Some((x, y, w, h)) = level_scissor(*r, area.reach, area.scene, target.size) {
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..3, 0..1);
        }
    }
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
            spread: DOWN_OFFSET,
        }
    }

    /// Sets the filter offset for a display scale (see [`spread`]); `true` when it changed.
    pub fn set_scale(&mut self, gpu: &GpuContext, pixels_per_point: f32) -> bool {
        let o = spread(pixels_per_point);
        if o == self.spread {
            return false;
        }
        self.spread = o;
        self.write_params(gpu);
        true
    }

    fn write_params(&self, gpu: &GpuContext) {
        for st in [
            &self.down_src,
            &self.down_half,
            &self.down_quarter,
            &self.up_eighth,
        ] {
            st.write(gpu, self.spread);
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
        self.write_params(gpu);
    }

    /// Records the 4-pass dual-Kawase blur (`src → ½ → ¼ → ⅛ → ¼`) inside `regions`
    /// (pixels of the scene texture of `scene` size). Zero allocation.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        regions: &BlurRegions,
        scene: (u32, u32),
    ) {
        let area = PassArea {
            regions,
            scene,
            reach: reach(self.spread),
        };
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_src.bind_group,
            &self.half,
            &area,
            "blur down 1/2",
        );
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_half.bind_group,
            &self.quarter,
            &area,
            "blur down 1/4",
        );
        run_pass(
            encoder,
            &self.down_pipeline,
            &self.down_quarter.bind_group,
            &self.eighth,
            &area,
            "blur down 1/8",
        );
        run_pass(
            encoder,
            &self.up_pipeline,
            &self.up_eighth.bind_group,
            &self.quarter,
            &area,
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

    #[test]
    fn spread_follows_the_display_scale() {
        assert_eq!(spread(1.0), 1.5);
        assert_eq!(spread(2.0), 3.0);
        assert_eq!(spread(0.5), 1.5, "never below the 1× radius");
        assert_eq!(spread(3.0), 3.0, "capped at 2×");
        assert_eq!(reach(spread(1.0)), 48.0);
        assert_eq!(reach(spread(2.0)), 96.0);
    }

    #[test]
    fn scissor_scales_grows_and_clamps() {
        // a 100 px square at (200, 100) in a 1920×1080 scene, at the half level
        let s = level_scissor([200.0, 100.0, 300.0, 200.0], 48.0, (1920, 1080), (960, 540));
        assert_eq!(s, Some((76, 26, 98, 98)));
        // at the edge: clamped
        let s = level_scissor([0.0, 0.0, 10.0, 10.0], 96.0, (1920, 1080), (240, 135));
        assert_eq!(s, Some((0, 0, 14, 14)));
        // outside the target: nothing
        assert_eq!(
            level_scissor([3000.0, 0.0, 3100.0, 10.0], 48.0, (1920, 1080), (960, 540)),
            None
        );
    }

    #[test]
    fn regions_ignore_empty_and_merge_past_capacity() {
        let mut r = BlurRegions::default();
        r.push([5.0, 5.0, 5.0, 9.0]);
        assert!(r.is_empty());
        for i in 0..MAX_REGIONS + 2 {
            let x = i as f32 * 10.0;
            r.push([x, 0.0, x + 5.0, 5.0]);
        }
        assert_eq!(r.len(), MAX_REGIONS);
        let last = r.iter().last().unwrap();
        assert_eq!(*last, [150.0, 0.0, 175.0, 5.0]);
    }
}
