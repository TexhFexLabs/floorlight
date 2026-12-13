//! The renderer: walls and floors, instanced blocks, and screen-space edge lines.

use bytemuck::{Pod, Zeroable};
use floorlight_house::{HouseGeometry, Mesh};
use glam::Vec3;

use crate::glow::{GlowInstance, cone_mesh, glow_color, glow_instances};
use crate::gpu::{DEPTH_FORMAT, GpuContext};
use crate::mem::{TrackedBuffer, TrackedTexture};
use crate::scene::{
    BlockInstance, CameraUniform, EdgeInstance, MeshVertex, Palette, SceneMesh, SceneObjects,
    edge_instances, index_chunks, scene_mesh, shadow_bounds, shadow_only_mesh,
};
use crate::shadow::{
    LightUniform, SHADOW_BIAS_CONSTANT, SHADOW_BIAS_SLOPE, SHADOW_SIZE_HIGH, ShadowMap,
    light_view_proj,
};
use crate::slots::{self, SlotState};

/// Premix factor for vertical wall faces (`mix(background, wall, WALL_SIDE_MIX)` in sRGB,
/// as the mockup's fill opacity; D16, preview 2).
pub const WALL_SIDE_MIX: f32 = 0.18;

fn to_srgb(l: f32) -> f32 {
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

fn to_linear(s: f32) -> f32 {
    if s <= 0.040_45 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// `mix(a, b, t)` of two linear colours, done in sRGB and returned linear.
fn mix_srgb(a: f32, b: f32, t: f32) -> f32 {
    let (a, b) = (to_srgb(a), to_srgb(b));
    to_linear(a + (b - a) * t)
}

/// Colours used by the shaders (second uniform).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct ColorsUniform {
    wall: [f32; 4],
    floor: [f32; 4],
    edge: [f32; 4],
    /// x: desaturation; y: the edge halo's strength (0 = off, ADR 0077).
    params: [f32; 4],
    /// What dimmed geometry fades toward.
    background: [f32; 4],
    /// The heatmap (P4.1.4): origin x, y and 1 / extent x, y of the field in world
    /// metres; all zero = off.
    heat: [f32; 4],
    /// The floor slot of each heat layer (8 floors).
    heat_slots: [[u32; 4]; 2],
    /// Premixed vertical wall face colour: `mix(background, wall, 0.18)` in sRGB (D16).
    wall_side: [f32; 4],
    /// Theme lamp glow colour (P8.2.3).
    glow: [f32; 4],
    /// The floor slab of outdoor rooms (P9.2).
    outdoor_floor: [f32; 4],
}

impl From<&Palette> for ColorsUniform {
    fn from(p: &Palette) -> Self {
        let wall_side = [
            mix_srgb(p.background[0], p.wall[0], WALL_SIDE_MIX),
            mix_srgb(p.background[1], p.wall[1], WALL_SIDE_MIX),
            mix_srgb(p.background[2], p.wall[2], WALL_SIDE_MIX),
            1.0,
        ];
        Self {
            wall: p.wall,
            floor: p.floor,
            // w: the theme's glow strength (edges.wgsl `fs_glow`, the neon look in common.wgsl)
            edge: [p.edge[0], p.edge[1], p.edge[2], p.edge_glow],
            params: [0.0; 4],
            background: p.background,
            heat: [0.0; 4],
            heat_slots: [[u32::MAX; 4]; 2],
            wall_side,
            glow: p.glow,
            outdoor_floor: p.outdoor_floor,
        }
    }
}

/// The edge halo's strength (ADR 0077): the theme's `edge_glow` where the level draws the
/// halo, else 0 (edges.wgsl reads it from `colors.params.y`).
fn edge_halo_strength(q: &crate::quality::QualitySettings, p: &Palette) -> f32 {
    if q.edge_halo { p.edge_glow } else { 0.0 }
}

/// The heatmap's layered field on the GPU (a 1 × 1 × 1 empty one while off).
struct HeatTexture {
    _texture: TrackedTexture,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32, u32),
}

impl HeatTexture {
    fn new(gpu: &GpuContext, size: (u32, u32, u32)) -> Self {
        let tracked = TrackedTexture::new(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some("heat"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: size.2,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            &gpu.mem,
        );
        let texture = tracked.texture.clone();
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self {
            _texture: tracked,
            texture,
            view,
            size,
        }
    }

    fn write_layer(&self, gpu: &GpuContext, layer: u32, texels: &[[u8; 2]]) {
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.size.0 * 2),
                rows_per_image: Some(self.size.1),
            },
            wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
        );
    }
}

struct MeshChunk {
    vertices: TrackedBuffer,
    indices: TrackedBuffer,
    count: u32,
    format: wgpu::IndexFormat,
}

struct Targets {
    msaa_color: Option<(TrackedTexture, wgpu::TextureView)>,
    depth: (TrackedTexture, wgpu::TextureView),
}

/// Draws one house. Create once, then `set_house`, then `render` per frame.
pub struct Renderer {
    color_format: wgpu::TextureFormat,
    msaa: u32,
    palette: Palette,
    globals: TrackedBuffer,
    colors: TrackedBuffer,
    desaturation: f32,
    /// The edge halo's strength in the colours uniform ([`edge_halo_strength`]).
    edge_halo: f32,
    bgl: wgpu::BindGroupLayout,
    slots: SlotTexture,
    heat: HeatTexture,
    heat_sampler: wgpu::Sampler,
    /// Whether the floors are tinted.
    heat_on: bool,
    slot_layout: crate::slots::SlotLayout,
    bind_group: wgpu::BindGroup,
    pipes: ScenePipelines,
    /// Every part shape in one buffer pair (P8.10.1, D34).
    atlas: crate::atlas::Atlas,
    /// The scene's shape groups (instance range per shape).
    groups: Vec<(floorlight_house::Shape, std::ops::Range<u32>)>,
    /// `groups` resolved against the atlas at the current level of detail.
    draws: Vec<(std::ops::Range<u32>, crate::atlas::AtlasRange)>,
    instances: Vec<BlockInstance>,
    instance_buf: Option<TrackedBuffer>,
    /// Staged but not yet written instances: the inclusive range of changed indices.
    pending_instances: Option<(u32, u32)>,
    /// Staged but not yet written slot texture rows: the inclusive range.
    pending_slot_rows: Option<(u32, u32)>,
    chunks: Vec<MeshChunk>,
    edges: Option<(TrackedBuffer, u32)>,
    glow: GlowPass,
    grid: crate::grid::GridPass,
    shadow: ShadowPass,
    /// Room-bound lamp light (L2, ADR 0052) and its uniform (binding 8).
    lamps: crate::lamps::LampLights,
    lamps_buf: TrackedBuffer,
    /// The shared pipeline layout (pipelines are rebuilt on an MSAA change).
    layout: wgpu::PipelineLayout,
    quality: crate::quality::QualitySettings,
    /// The window size; the scene is drawn at `render_size()`.
    window: (u32, u32),
    max_dim: u32,
    blit: Blit,
    /// The cached 3D scene colour texture (render-scale aware) and its blit bind group (P8.2.1).
    scene: SceneTarget,
    /// Optional dual-Kawase backdrop blur chain (High quality only, P8.2.2).
    blur: Option<crate::blur::BlurChain>,
    /// Contact shadows: ambient occlusion at High and Ultra (ADR 0045, 0052).
    ssao: Option<crate::ssao::SsaoPass>,
    blur_runs: u64,
    /// The scene render and the regions the backdrop was last blurred for.
    last_blur: Option<(u64, crate::blur::BlurRegions)>,
    /// The regions in scene pixels (reused, no allocation).
    blur_scratch: crate::blur::BlurRegions,
    /// The display scale for the blur radius ([`Self::set_backdrop_scale`]).
    backdrop_scale: f32,
    backdrop_rev: u64,
    targets: Targets,
    scene_renders: u64,
    draw_calls: u32,
    /// The last scene pass drew the edge glow.
    edge_glow_drawn: bool,
}

/// The sun's cached shadow map (P5.2.2).
struct ShadowPass {
    /// 1 × 1 until a sun is set, then `size`.
    map: ShadowMap,
    size: u32,
    sampler: wgpu::Sampler,
    light: TrackedBuffer,
    bind_group: wgpu::BindGroup,
    mesh_pipeline: wgpu::RenderPipeline,
    block_pipeline: wgpu::RenderPipeline,
    /// The shadow-only ceiling slabs.
    ceiling: Vec<MeshChunk>,
    bounds: (Vec3, Vec3),
    sun: Option<Vec3>,
    day: bool,
    dirty: bool,
    renders: u64,
    last: bool,
    /// 16-tap PCF (Ultra, ADR 0045).
    /// Shadow taps: 4, 9 or 16 (`QualitySettings::pcf_taps`).
    pcf_taps: u32,
}

impl ShadowPass {
    fn new(gpu: &GpuContext) -> Self {
        let light = TrackedBuffer::with_data(
            &gpu.device,
            "light",
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            bytemuck::bytes_of(&LightUniform::NONE),
            &gpu.mem,
        );
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("shadow"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: light.buffer.as_entire_binding(),
            }],
        });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("shadow"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
            });
        let depth_only =
            |label: &str, entry: &str, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| {
                gpu.device
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&layout),
                        vertex: wgpu::VertexState {
                            module: &module,
                            entry_point: Some(entry),
                            compilation_options: Default::default(),
                            buffers,
                        },
                        primitive: Default::default(),
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: DEPTH_FORMAT,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(wgpu::CompareFunction::LessEqual),
                            stencil: Default::default(),
                            bias: wgpu::DepthBiasState {
                                constant: SHADOW_BIAS_CONSTANT,
                                slope_scale: SHADOW_BIAS_SLOPE,
                                clamp: 0.0,
                            },
                        }),
                        multisample: Default::default(),
                        fragment: None,
                        multiview_mask: None,
                        cache: None,
                    })
            };
        let mesh_pipeline = depth_only(
            "shadow meshes",
            "vs_mesh",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MeshVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &MESH_ATTRS,
            })],
        );
        let block_pipeline = depth_only(
            "shadow blocks",
            "vs_block",
            &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &CUBE_ATTRS,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<BlockInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &INSTANCE_ATTRS,
                }),
            ],
        );
        Self {
            map: ShadowMap::new(gpu, 1),
            size: SHADOW_SIZE_HIGH,
            sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadow"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
            light,
            bind_group,
            mesh_pipeline,
            block_pipeline,
            ceiling: Vec::new(),
            bounds: (Vec3::ZERO, Vec3::ONE),
            sun: None,
            day: false,
            dirty: true,
            renders: 0,
            last: false,
            pcf_taps: 9,
        }
    }

    /// The light uniform of the current sun: the shadow matrix and the face light (L1).
    /// Without a sun, the fixed key light stands in for it, with no shadow.
    fn uniform(&self) -> LightUniform {
        let face = crate::lighting::face_light(self.sun, self.day);
        let rgb = |c: [f32; 3]| [c[0], c[1], c[2], 0.0];
        let base = LightUniform {
            sky: rgb(face.sky),
            ground: rgb(face.ground),
            sun: rgb(face.sun),
            ..LightUniform::NONE
        };
        match self.sun {
            Some(dir) => LightUniform {
                view_proj: light_view_proj(dir, self.bounds.0, self.bounds.1).to_cols_array_2d(),
                dir: dir.normalize_or(Vec3::Z).extend(0.0).to_array(),
                params: [
                    1.0,
                    if self.day { 1.0 } else { 0.0 },
                    1.0 / self.map.size as f32,
                    // common.wgsl `sun_visibility`: 0 = 3×3, 1 = 16 Poisson, 2 = 2×2
                    match self.pcf_taps {
                        16.. => 1.0,
                        ..=4 => 2.0,
                        _ => 0.0,
                    },
                ],
                ..base
            },
            None => LightUniform {
                dir: crate::lighting::KEY_DIR.normalize().extend(0.0).to_array(),
                ..base
            },
        }
    }

    fn write_light(&self, gpu: &GpuContext) {
        gpu.queue
            .write_buffer(&self.light.buffer, 0, bytemuck::bytes_of(&self.uniform()));
    }

    /// Whether this frame renders the map.
    fn due(&self) -> bool {
        // `day` starts at −0.833° apparent elevation; below 0 the light would come from
        // below the floor (review N1)
        self.dirty && self.day && self.sun.is_some_and(|d| d.z > 0.0)
    }
}

/// Uploads a mesh as u16 (or u32) index chunks.
fn make_chunks(gpu: &GpuContext, mesh: &SceneMesh) -> Vec<MeshChunk> {
    index_chunks(mesh, gpu.index_u32)
        .into_iter()
        .map(|c| {
            let vertices = TrackedBuffer::with_data(
                &gpu.device,
                "scene vertices",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&c.vertices),
                &gpu.mem,
            );
            let (indices, format) = if gpu.index_u32 {
                (
                    TrackedBuffer::with_data(
                        &gpu.device,
                        "scene indices",
                        wgpu::BufferUsages::INDEX,
                        bytemuck::cast_slice(&c.indices),
                        &gpu.mem,
                    ),
                    wgpu::IndexFormat::Uint32,
                )
            } else {
                let small: Vec<u16> = c.indices.iter().map(|&i| i as u16).collect();
                (
                    TrackedBuffer::with_data(
                        &gpu.device,
                        "scene indices",
                        wgpu::BufferUsages::INDEX,
                        bytemuck::cast_slice(&small),
                        &gpu.mem,
                    ),
                    wgpu::IndexFormat::Uint16,
                )
            };
            MeshChunk {
                vertices,
                indices,
                count: c.indices.len() as u32,
                format,
            }
        })
        .collect()
}

/// The lamp glow pass (P5.1.1): quad kinds `0..cone_start`, cones after.
struct GlowPass {
    quad_pipeline: wgpu::RenderPipeline,
    cone_pipeline: wgpu::RenderPipeline,
    cone: (TrackedBuffer, TrackedBuffer, u32),
    instances: Vec<GlowInstance>,
    cone_start: u32,
    /// Per block instance slot: the (up to two) glows that follow it.
    of_slot: Vec<[u32; 2]>,
    buf: Option<TrackedBuffer>,
    /// Staged but not yet written glows: the inclusive range.
    pending: Option<(u32, u32)>,
    cones: bool,
    /// Off in the editor's plan view.
    enabled: bool,
}

/// Grows an inclusive range to contain `i`.
fn widen(range: Option<(u32, u32)>, i: u32) -> (u32, u32) {
    range.map_or((i, i), |(a, b)| (a.min(i), b.max(i)))
}

fn shader(gpu: &GpuContext, label: &str, body: &str) -> wgpu::ShaderModule {
    let source = format!("{}\n{}", include_str!("shaders/common.wgsl"), body);
    gpu.device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        })
}

/// Unit cube (−0.5…0.5): 24 vertices with face normals, 36 u16 indices, CCW outward.
pub(crate) fn unit_cube() -> (Vec<[f32; 6]>, Vec<u16>) {
    let mut m = Mesh::default();
    let h = 0.5;
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    for (n, quad) in [
        (
            Vec3::X,
            [v(h, -h, -h), v(h, h, -h), v(h, h, h), v(h, -h, h)],
        ),
        (
            Vec3::NEG_X,
            [v(-h, -h, -h), v(-h, h, -h), v(-h, h, h), v(-h, -h, h)],
        ),
        (
            Vec3::Y,
            [v(-h, h, -h), v(h, h, -h), v(h, h, h), v(-h, h, h)],
        ),
        (
            Vec3::NEG_Y,
            [v(-h, -h, -h), v(h, -h, -h), v(h, -h, h), v(-h, -h, h)],
        ),
        (
            Vec3::Z,
            [v(-h, -h, h), v(h, -h, h), v(h, h, h), v(-h, h, h)],
        ),
        (
            Vec3::NEG_Z,
            [v(-h, -h, -h), v(h, -h, -h), v(h, h, -h), v(-h, h, -h)],
        ),
    ] {
        m.quad_facing(quad, n, 0);
    }
    let verts = m
        .positions
        .iter()
        .zip(&m.normals)
        .map(|(p, n)| [p[0], p[1], p[2], n[0], n[1], n[2]])
        .collect();
    let idx = m.indices.iter().map(|&i| i as u16).collect();
    (verts, idx)
}

/// Segments of the unit cylinder (lamp heads, cylinder objects).
pub const CYLINDER_SEGMENTS: u16 = 16;

/// Unit cylinder around +Z (radius 0.5, z −0.5…0.5): smooth sides and flat caps, u16
/// indices, CCW outward.
pub(crate) fn unit_cylinder(segments: u16) -> (Vec<[f32; 6]>, Vec<u16>) {
    let mut v: Vec<[f32; 6]> = Vec::new();
    let mut i: Vec<u16> = Vec::new();
    let ring = |k: u16| {
        let a = std::f32::consts::TAU * f32::from(k) / f32::from(segments);
        (a.cos(), a.sin())
    };
    // sides: a bottom/top pair per ring vertex (the seam vertex is duplicated)
    for k in 0..=segments {
        let (c, s) = ring(k);
        v.push([0.5 * c, 0.5 * s, -0.5, c, s, 0.0]);
        v.push([0.5 * c, 0.5 * s, 0.5, c, s, 0.0]);
    }
    for k in 0..segments {
        let (b0, t0, b1, t1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
        i.extend_from_slice(&[b0, b1, t1, b0, t1, t0]);
    }
    // caps: a centre and a ring each
    for (z, nz) in [(0.5f32, 1.0f32), (-0.5, -1.0)] {
        let centre = v.len() as u16;
        v.push([0.0, 0.0, z, 0.0, 0.0, nz]);
        for k in 0..segments {
            let (c, s) = ring(k);
            v.push([0.5 * c, 0.5 * s, z, 0.0, 0.0, nz]);
        }
        for k in 0..segments {
            let (a, b) = (centre + 1 + k, centre + 1 + (k + 1) % segments);
            if nz > 0.0 {
                i.extend_from_slice(&[centre, a, b]);
            } else {
                i.extend_from_slice(&[centre, b, a]);
            }
        }
    }
    (v, i)
}

/// The slot texture and its CPU copy (P2.3.1).
struct SlotTexture {
    texture: TrackedTexture,
    view: wgpu::TextureView,
    states: Vec<SlotState>,
}

impl SlotTexture {
    fn new(gpu: &GpuContext, n: usize) -> Self {
        let (w, h) = slots::texture_size(n);
        let texture = TrackedTexture::new(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some("slots"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            &gpu.mem,
        );
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let t = Self {
            texture,
            view,
            states: vec![SlotState::NORMAL; (w * h) as usize],
        };
        t.write_rows(gpu, 0, h);
        t
    }

    fn write_rows(&self, gpu: &GpuContext, first: u32, last_excl: u32) {
        let w = slots::SLOT_ROW;
        let (s, e) = ((first * w) as usize, (last_excl * w) as usize);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: first,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&self.states[s..e]),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 16),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: w,
                height: last_excl - first,
                depth_or_array_layers: 1,
            },
        );
    }
}

struct BindParts<'a> {
    globals: &'a TrackedBuffer,
    colors: &'a TrackedBuffer,
    lamps: &'a TrackedBuffer,
    slots: &'a SlotTexture,
    heat: &'a HeatTexture,
    sampler: &'a wgpu::Sampler,
    shadow: &'a ShadowPass,
}

fn make_bind_group(
    gpu: &GpuContext,
    bgl: &wgpu::BindGroupLayout,
    parts: BindParts<'_>,
) -> wgpu::BindGroup {
    let BindParts {
        globals,
        colors,
        lamps,
        slots,
        heat,
        sampler,
        shadow,
    } = parts;
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("globals"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: colors.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&slots.view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&heat.view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&shadow.map.view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::Sampler(&shadow.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: shadow.light.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: lamps.buffer.as_entire_binding(),
            },
        ],
    })
}

const MESH_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Uint32, 3 => Uint32, 4 => Uint32
];
const CUBE_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
const INSTANCE_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4,
    8 => Uint32x4
];
const EDGE_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Uint32, 3 => Uint32, 4 => Uint32
];
const GLOW_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Uint32x4
];
const CONE_ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x3];

/// Additive, depth tested, no depth write; the target's alpha stays.
fn glow_pipeline(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    msaa: u32,
    module: &wgpu::ShaderModule,
    cone: bool,
) -> wgpu::RenderPipeline {
    let instance = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GlowInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &GLOW_ATTRS,
    };
    let cone_layout = wgpu::VertexBufferLayout {
        array_stride: 12,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &CONE_ATTRS,
    };
    let quad_buffers = [Some(instance.clone())];
    let cone_buffers = [Some(cone_layout), Some(instance)];
    let (vs, fs, buffers, cull): (_, _, &[_], _) = if cone {
        ("vs_cone", "fs_cone", &cone_buffers, Some(wgpu::Face::Back))
    } else {
        ("vs_quad", "fs_quad", &quad_buffers, None)
    };
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let keep = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if cone { "glow cones" } else { "glow quads" }),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: cull,
                ..Default::default()
            },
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
                module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: add,
                        alpha: keep,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

impl GlowPass {
    fn new(
        gpu: &GpuContext,
        layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        msaa: u32,
    ) -> Self {
        let module = shader(gpu, "glow", include_str!("shaders/glow.wgsl"));
        let (v, i) = cone_mesh();
        let cone = (
            TrackedBuffer::with_data(
                &gpu.device,
                "cone",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&v),
                &gpu.mem,
            ),
            TrackedBuffer::with_data(
                &gpu.device,
                "cone",
                wgpu::BufferUsages::INDEX,
                bytemuck::cast_slice(&i),
                &gpu.mem,
            ),
            i.len() as u32,
        );
        Self {
            quad_pipeline: glow_pipeline(gpu, layout, format, msaa, &module, false),
            cone_pipeline: glow_pipeline(gpu, layout, format, msaa, &module, true),
            cone,
            instances: Vec::new(),
            cone_start: 0,
            of_slot: Vec::new(),
            buf: None,
            pending: None,
            cones: true,
            enabled: true,
        }
    }

    /// New pipelines for another MSAA count (P5.3.2).
    fn rebuild(
        &mut self,
        gpu: &GpuContext,
        layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        msaa: u32,
    ) {
        let module = shader(gpu, "glow", include_str!("shaders/glow.wgsl"));
        self.quad_pipeline = glow_pipeline(gpu, layout, format, msaa, &module, false);
        self.cone_pipeline = glow_pipeline(gpu, layout, format, msaa, &module, true);
    }

    fn set(&mut self, gpu: &GpuContext, objects: &SceneObjects) {
        let (instances, cone_start, of_slot) = glow_instances(&objects.glows, &objects.instances);
        self.buf = (!instances.is_empty()).then(|| {
            TrackedBuffer::with_data(
                &gpu.device,
                "glows",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                bytemuck::cast_slice(&instances),
                &gpu.mem,
            )
        });
        self.instances = instances;
        self.cone_start = cone_start;
        self.of_slot = of_slot;
        self.pending = None;
    }

    /// Copies an emitter's state into its glows. No allocation.
    fn stage(&mut self, slot: u32, inst: &BlockInstance) {
        let Some(pair) = self.of_slot.get(slot as usize) else {
            return;
        };
        for &g in pair {
            if let Some(dst) = self.instances.get_mut(g as usize) {
                dst.color = glow_color(inst.emissive);
                dst.meta[1] = inst.slot[0];
                self.pending = Some(widen(self.pending, g));
            }
        }
    }

    fn flush(&mut self, gpu: &GpuContext) {
        if let (Some((a, b)), Some(buf)) = (self.pending.take(), &self.buf) {
            let (s, e) = (a as usize, (b as usize + 1).min(self.instances.len()));
            if s < e {
                gpu.queue.write_buffer(
                    &buf.buffer,
                    a as u64 * std::mem::size_of::<GlowInstance>() as u64,
                    bytemuck::cast_slice(&self.instances[s..e]),
                );
            }
        }
    }

    /// Records the glow draws; returns how many were issued.
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) -> u32 {
        let Some(buf) = &self.buf else {
            return 0;
        };
        if !self.enabled {
            return 0;
        }
        let n = self.instances.len() as u32;
        let split = self.cone_start.min(n);
        let mut calls = 0;
        if split > 0 {
            pass.set_pipeline(&self.quad_pipeline);
            pass.set_vertex_buffer(0, buf.buffer.slice(..));
            pass.draw(0..6, 0..split);
            calls += 1;
        }
        if self.cones && split < n {
            let (v, i, count) = &self.cone;
            pass.set_pipeline(&self.cone_pipeline);
            pass.set_vertex_buffer(0, v.buffer.slice(..));
            pass.set_vertex_buffer(1, buf.buffer.slice(..));
            pass.set_index_buffer(i.buffer.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..*count, 0, split..n);
            calls += 1;
        }
        calls
    }
}

struct PipelineSpec<'a> {
    label: &'a str,
    body: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    cull: Option<wgpu::Face>,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
    /// `LessEqual` everywhere but the x-ray pass (`Greater`, ADR 0064).
    depth_compare: wgpu::CompareFunction,
    /// Vertex and fragment entry points.
    entries: (&'a str, &'a str),
}

fn pipeline(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    msaa: u32,
    spec: &PipelineSpec<'_>,
) -> wgpu::RenderPipeline {
    let module = shader(gpu, spec.label, spec.body);
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(spec.label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(spec.entries.0),
                compilation_options: Default::default(),
                buffers: spec.buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: spec.cull,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(spec.depth_write),
                depth_compare: Some(spec.depth_compare),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: msaa,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(spec.entries.1),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: spec.blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

fn make_targets(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    msaa: u32,
    size: (u32, u32),
    sampled_depth: bool,
) -> Targets {
    let extent = wgpu::Extent3d {
        width: size.0.max(1),
        height: size.1.max(1),
        depth_or_array_layers: 1,
    };
    let tex = |label: &str, format: wgpu::TextureFormat| {
        let t = TrackedTexture::new(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: msaa,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
            &gpu.mem,
        );
        let view = t.texture.create_view(&Default::default());
        (t, view)
    };
    let depth = if sampled_depth {
        // SSAO reads the depth (Ultra, ADR 0045)
        let t = TrackedTexture::new(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some("depth"),
                size: extent,
                mip_level_count: 1,
                sample_count: msaa,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &gpu.mem,
        );
        let view = t.texture.create_view(&Default::default());
        (t, view)
    } else {
        tex("depth", DEPTH_FORMAT)
    };
    Targets {
        msaa_color: (msaa > 1).then(|| tex("msaa colour", format)),
        depth,
    }
}

/// The wall, block and edge pipelines for one MSAA count.
fn scene_pipelines(
    gpu: &GpuContext,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    msaa: u32,
) -> ScenePipelines {
    let mesh_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<MeshVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &MESH_ATTRS,
    };
    let cube_layout = wgpu::VertexBufferLayout {
        array_stride: 24,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &CUBE_ATTRS,
    };
    let instance_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<BlockInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &INSTANCE_ATTRS,
    };
    let edge_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<EdgeInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &EDGE_ATTRS,
    };
    let wall_pipeline = pipeline(
        gpu,
        layout,
        format,
        msaa,
        &PipelineSpec {
            label: "walls",
            body: include_str!("shaders/walls.wgsl"),
            buffers: &[Some(mesh_layout)],
            cull: Some(wgpu::Face::Back),
            blend: None,
            depth_write: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            entries: ("vs_main", "fs_main"),
        },
    );
    let block_pipeline = pipeline(
        gpu,
        layout,
        format,
        msaa,
        &PipelineSpec {
            label: "blocks",
            body: include_str!("shaders/blocks.wgsl"),
            buffers: &[Some(cube_layout), Some(instance_layout)],
            cull: Some(wgpu::Face::Back),
            blend: None,
            depth_write: true,
            depth_compare: wgpu::CompareFunction::LessEqual,
            entries: ("vs_main", "fs_main"),
        },
    );
    let edge_pipeline = pipeline(
        gpu,
        layout,
        format,
        msaa,
        &PipelineSpec {
            label: "edges",
            body: include_str!("shaders/edges.wgsl"),
            buffers: &[Some(edge_layout.clone())],
            cull: None,
            // premultiplied: the core blends over, the halo adds (ADR 0077)
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            depth_write: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            entries: ("vs_main", "fs_main"),
        },
    );
    // the x-ray pass (ADR 0064): the same segments where something hides them
    let edge_hidden_pipeline = pipeline(
        gpu,
        layout,
        format,
        msaa,
        &PipelineSpec {
            label: "edges hidden",
            body: include_str!("shaders/edges.wgsl"),
            buffers: &[Some(edge_layout.clone())],
            cull: None,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            depth_write: false,
            depth_compare: wgpu::CompareFunction::Greater,
            entries: ("vs_hidden", "fs_hidden"),
        },
    );
    // the edge glow (ADR 0056): the same segments, wide and soft, added on top
    let edge_glow_pipeline = pipeline(
        gpu,
        layout,
        format,
        msaa,
        &PipelineSpec {
            label: "edge glow",
            body: include_str!("shaders/edges.wgsl"),
            buffers: &[Some(edge_layout)],
            cull: None,
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            }),
            depth_write: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            entries: ("vs_glow", "fs_glow"),
        },
    );
    ScenePipelines {
        wall: wall_pipeline,
        block: block_pipeline,
        edge: edge_pipeline,
        edge_hidden: edge_hidden_pipeline,
        edge_glow: edge_glow_pipeline,
    }
}

/// The scene pipelines that depend on the MSAA count.
struct ScenePipelines {
    wall: wgpu::RenderPipeline,
    block: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    edge_hidden: wgpu::RenderPipeline,
    edge_glow: wgpu::RenderPipeline,
}

/// Stretches the scaled scene onto the surface (P5.3.2).
struct Blit {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Blit {
    fn new(gpu: &GpuContext, format: wgpu::TextureFormat) -> Self {
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("blit"),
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
                ],
            });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("blit"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("blit"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/blit.wgsl").into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blit"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blit"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            bgl,
            sampler,
        }
    }
}

/// The cached 3D scene colour texture (at `render_size()`) and its blit bind group (P8.2.1).
struct SceneTarget {
    texture: TrackedTexture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

fn make_scene_target(
    gpu: &GpuContext,
    blit: &Blit,
    format: wgpu::TextureFormat,
    size: (u32, u32),
) -> SceneTarget {
    let texture = TrackedTexture::new(
        &gpu.device,
        &wgpu::TextureDescriptor {
            label: Some("scene"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        },
        &gpu.mem,
    );
    let view = texture.texture.create_view(&Default::default());
    let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("blit"),
        layout: &blit.bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&blit.sampler),
            },
        ],
    });
    SceneTarget {
        texture,
        view,
        bind_group,
    }
}

impl Renderer {
    pub fn new(
        gpu: &GpuContext,
        color_format: wgpu::TextureFormat,
        size: (u32, u32),
        palette: Palette,
    ) -> Self {
        let msaa = crate::gpu::supported_msaa(&gpu.adapter, color_format, gpu.msaa);
        let uniform = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        let globals = TrackedBuffer::new(
            &gpu.device,
            &wgpu::BufferDescriptor {
                label: Some("globals"),
                size: std::mem::size_of::<CameraUniform>() as u64,
                usage: uniform,
                mapped_at_creation: false,
            },
            &gpu.mem,
        );
        let colors = TrackedBuffer::with_data(
            &gpu.device,
            "colours",
            uniform,
            bytemuck::bytes_of(&ColorsUniform {
                // `new` starts at High (below), which draws the halo
                params: [
                    0.0,
                    edge_halo_strength(
                        &crate::quality::QualitySettings::of(crate::quality::Quality::High),
                        &palette,
                    ),
                    0.0,
                    0.0,
                ],
                ..ColorsUniform::from(&palette)
            }),
            &gpu.mem,
        );
        let entry = |binding: u32, visibility: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("globals"),
                entries: &[
                    entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                    entry(1, wgpu::ShaderStages::VERTEX_FRAGMENT),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                    entry(7, wgpu::ShaderStages::FRAGMENT),
                    entry(8, wgpu::ShaderStages::FRAGMENT),
                ],
            });
        let slots = SlotTexture::new(gpu, 1);
        let heat = HeatTexture::new(gpu, (1, 1, 1));
        let heat_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("heat"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow = ShadowPass::new(gpu);
        shadow.write_light(gpu);
        let lamps_buf = TrackedBuffer::with_data(
            &gpu.device,
            "lamps",
            uniform,
            bytemuck::bytes_of(&crate::lamps::LampsUniform::zeroed()),
            &gpu.mem,
        );
        let bind_group = make_bind_group(
            gpu,
            &bgl,
            BindParts {
                globals: &globals,
                colors: &colors,
                lamps: &lamps_buf,
                slots: &slots,
                heat: &heat,
                sampler: &heat_sampler,
                shadow: &shadow,
            },
        );
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("floorlight"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let pipes = scene_pipelines(gpu, &layout, color_format, msaa);
        let glow = GlowPass::new(gpu, &layout, color_format, msaa);
        let grid = crate::grid::GridPass::new(gpu, &bgl, color_format, msaa, &palette);
        let atlas = crate::atlas::Atlas::new(gpu, &floorlight_house::presets::kit_shapes());
        let blit = Blit::new(gpu, color_format);
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let quality = crate::quality::QualitySettings {
            msaa,
            ..crate::quality::QualitySettings::of(crate::quality::Quality::High)
        };
        let render_sz = crate::quality::scene_size_within(size, quality.scale, max_dim);
        let scene = make_scene_target(gpu, &blit, color_format, render_sz);
        let blur = quality
            .backdrop_blur
            .then(|| crate::blur::BlurChain::new(gpu, color_format, render_sz, &scene.view));
        let backdrop_rev = u64::from(blur.is_some());
        let ssao_on = quality.ssao && msaa > 1 && gpu.info.backend != wgpu::Backend::Gl;
        let targets = make_targets(gpu, color_format, msaa, render_sz, ssao_on);
        let ssao = ssao_on
            .then(|| crate::ssao::SsaoPass::new(gpu, color_format, &targets.depth.1, render_sz));
        let mut lamps = crate::lamps::LampLights::new();
        lamps.set_max(quality.lamp_lights as usize);
        Self {
            color_format,
            msaa,
            palette,
            globals,
            colors,
            desaturation: 0.0,
            edge_halo: edge_halo_strength(&quality, &palette),
            bgl,
            slots,
            heat,
            heat_sampler,
            heat_on: false,
            slot_layout: crate::slots::SlotLayout::default(),
            bind_group,
            pipes,
            atlas,
            groups: Vec::new(),
            draws: Vec::new(),
            instances: Vec::new(),
            instance_buf: None,
            pending_instances: None,
            pending_slot_rows: None,
            chunks: Vec::new(),
            edges: None,
            glow,
            grid,
            shadow,
            lamps,
            lamps_buf,
            layout,
            quality,
            window: size,
            max_dim,
            blit,
            scene,
            blur,
            blur_runs: 0,
            last_blur: None,
            blur_scratch: Default::default(),
            backdrop_scale: 1.0,
            ssao,
            backdrop_rev,
            targets,
            scene_renders: 0,
            draw_calls: 0,
            edge_glow_drawn: false,
        }
    }

    /// The window size.
    pub fn size(&self) -> (u32, u32) {
        self.window
    }

    /// The size the scene is drawn at (capped to ADR 0035, then scaled; P5.3.2, P8.2.2).
    pub fn render_size(&self) -> (u32, u32) {
        crate::quality::scene_size_within(self.window, self.quality.scale, self.max_dim)
    }

    /// The shadow map size of the current preset.
    pub fn shadow_size(&self) -> u32 {
        self.shadow.size
    }

    /// Applies a quality preset (P5.3.2): pipelines and targets are recreated once when
    /// MSAA or the scale change, the shadow map is resized and marked dirty, cones follow.
    /// The same preset again does nothing. 4× MSAA falls back to 1× where unsupported.
    pub fn set_quality(&mut self, gpu: &GpuContext, q: crate::quality::QualitySettings) {
        // Mobile leaves MSAA to WebGPU (ADR 0065)
        let wanted = if !q.msaa_on_gl && gpu.info.backend == wgpu::Backend::Gl {
            1
        } else {
            q.msaa
        };
        let msaa = crate::gpu::supported_msaa(&gpu.adapter, self.color_format, wanted);
        let q = crate::quality::QualitySettings { msaa, ..q };
        if q == self.quality {
            return;
        }
        if msaa != self.msaa {
            self.msaa = msaa;
            self.pipes = scene_pipelines(gpu, &self.layout, self.color_format, msaa);
            self.glow
                .rebuild(gpu, &self.layout, self.color_format, msaa);
            self.grid.rebuild(gpu, self.color_format, msaa);
        }
        if q.pcf_taps != self.shadow.pcf_taps {
            self.shadow.pcf_taps = q.pcf_taps;
            self.shadow.write_light(gpu);
        }
        if q.shadow != self.shadow.size {
            self.shadow.size = q.shadow;
            if self.shadow.map.size != 1 {
                self.shadow.map = ShadowMap::new(gpu, q.shadow);
                self.rebind(gpu);
            }
            self.shadow.dirty = true;
            self.shadow.write_light(gpu);
        }
        self.glow.cones = q.cones;
        self.lamps.set_max(q.lamp_lights as usize);
        self.quality = q;
        self.write_params(gpu);
        self.resolve_draws();
        self.remake_targets(gpu);
    }

    fn remake_targets(&mut self, gpu: &GpuContext) {
        let size = self.render_size();
        // SSAO needs a multisampled depth it can read (High and Ultra; MSAA 1 has no
        // SSAO); WebGL2 cannot sample a multisampled depth texture
        let ssao = self.quality.ssao && self.msaa > 1 && gpu.info.backend != wgpu::Backend::Gl;
        self.targets = make_targets(gpu, self.color_format, self.msaa, size, ssao);
        if ssao {
            match &mut self.ssao {
                Some(s) => s.resize(gpu, &self.targets.depth.1, size),
                None => {
                    self.ssao = Some(crate::ssao::SsaoPass::new(
                        gpu,
                        self.color_format,
                        &self.targets.depth.1,
                        size,
                    ))
                }
            }
        } else {
            self.ssao = None;
        }
        self.scene = make_scene_target(gpu, &self.blit, self.color_format, size);
        self.last_blur = None;
        if self.quality.backdrop_blur {
            match &mut self.blur {
                Some(b) => b.resize(gpu, size, &self.scene.view),
                None => {
                    let mut b =
                        crate::blur::BlurChain::new(gpu, self.color_format, size, &self.scene.view);
                    b.set_scale(gpu, self.backdrop_scale);
                    self.blur = Some(b);
                }
            }
            self.backdrop_rev += 1;
        } else if self.blur.take().is_some() {
            self.backdrop_rev += 1;
        }
    }

    pub fn msaa(&self) -> u32 {
        self.msaa
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Switches the theme colours (P5.3.1): the clear colour and the wall, floor and edge
    /// uniform. Block colours live in the instances: the caller re-uploads them
    /// (`object_instances(house, &palette)` and `set_house`). Never called per frame.
    pub fn set_palette(&mut self, gpu: &GpuContext, palette: Palette) {
        self.palette = palette;
        let c = ColorsUniform::from(&palette);
        gpu.queue.write_buffer(
            &self.colors.buffer,
            0,
            bytemuck::cast_slice(&[c.wall, c.floor, c.edge]),
        );
        gpu.queue.write_buffer(
            &self.colors.buffer,
            std::mem::offset_of!(ColorsUniform, background) as u64,
            bytemuck::bytes_of(&c.background),
        );
        gpu.queue.write_buffer(
            &self.colors.buffer,
            std::mem::offset_of!(ColorsUniform, wall_side) as u64,
            bytemuck::cast_slice(&[c.wall_side, c.glow, c.outdoor_floor]),
        );
        self.grid.set_palette(gpu, &palette);
        self.write_params(gpu);
    }

    /// Moves the ground grid to the active floor's elevation (P8.2.3, D15).
    pub fn set_grid_elevation(&mut self, gpu: &GpuContext, elevation: f32) {
        self.grid.set_elevation(gpu, elevation, &self.palette);
    }

    /// Recreates the render targets. A 0 × 0 size (minimised window) is ignored and the
    /// renderer stays valid.
    pub fn resize(&mut self, gpu: &GpuContext, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || size == self.window {
            return;
        }
        self.window = size;
        self.remake_targets(gpu);
    }

    /// Uploads a house: wall/floor meshes, edges and one block instance per object.
    pub fn set_house(&mut self, gpu: &GpuContext, geo: &HouseGeometry, objects: &SceneObjects) {
        self.chunks = make_chunks(gpu, &scene_mesh(geo));
        self.shadow.ceiling = make_chunks(gpu, &shadow_only_mesh(geo));
        // objects outside the walls cast too (review N2)
        self.shadow.bounds = match crate::scene::instance_bounds(&objects.instances) {
            Some((lo, hi)) => {
                let (a, b) = shadow_bounds(geo);
                (a.min(lo), b.max(hi))
            }
            None => shadow_bounds(geo),
        };
        self.shadow.dirty = true;
        self.shadow.write_light(gpu);
        let grid_elev = geo
            .floors
            .first()
            .and_then(|f| f.meshes.floor.positions.first().map(|p| p[2]))
            .unwrap_or(0.0);
        self.grid
            .set_scene(gpu, self.shadow.bounds, grid_elev, &self.palette);
        self.slot_layout = crate::slots::SlotLayout::of(geo);
        self.slots = SlotTexture::new(gpu, self.slot_layout.len());
        self.rebind(gpu);
        let mut heat_slots = [[u32::MAX; 4]; 2];
        for (i, s) in heat_slots.iter_mut().flatten().enumerate() {
            if i < geo.floors.len() {
                *s = self.slot_layout.floor_slot(i);
            }
        }
        gpu.queue.write_buffer(
            &self.colors.buffer,
            std::mem::offset_of!(ColorsUniform, heat_slots) as u64,
            bytemuck::bytes_of(&heat_slots),
        );
        let mut edges = edge_instances(geo);
        // lamp symbols, lamp outlines and object footprints (ADR 0064)
        edges.extend_from_slice(&objects.edges);
        self.edges = (!edges.is_empty()).then(|| {
            (
                TrackedBuffer::with_data(
                    &gpu.device,
                    "edges",
                    wgpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(&edges),
                    &gpu.mem,
                ),
                edges.len() as u32,
            )
        });
        self.instances = objects.instances.clone();
        self.pending_instances = None;
        self.groups = objects.groups.clone();
        self.resolve_draws();
        self.instance_buf = (!self.instances.is_empty()).then(|| {
            TrackedBuffer::with_data(
                &gpu.device,
                "instances",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                bytemuck::cast_slice(&self.instances),
                &gpu.mem,
            )
        });
        self.glow.set(gpu, objects);
        self.lamps.set(&objects.lamps, &self.instances);
        self.flush_lamps(gpu);
    }

    /// Uploads the lamp light uniform if a light changed (L2). No allocation.
    fn flush_lamps(&mut self, gpu: &GpuContext) {
        if let Some(u) = self.lamps.take_uniform() {
            gpu.queue
                .write_buffer(&self.lamps_buf.buffer, 0, bytemuck::bytes_of(u));
        }
    }

    /// Number of lamp lights in the last upload (L2).
    pub fn lamp_lights_active(&self) -> u32 {
        self.lamps.active()
    }

    /// The lamp lights (sources and state).
    pub fn lamp_lights(&self) -> &crate::lamps::LampLights {
        &self.lamps
    }

    /// The sun (P5.2.2): the direction toward it ([`crate::sun_direction`]) and whether it
    /// is day. `None`: no sun known, today's fixed key light. Any change marks the shadow
    /// map dirty (the core already applies the 1° rule).
    pub fn set_sun(&mut self, gpu: &GpuContext, sun: Option<Vec3>, day: bool) {
        if self.shadow.sun == sun && self.shadow.day == day {
            return;
        }
        self.shadow.sun = sun;
        self.shadow.day = day;
        self.shadow.dirty = true;
        if sun.is_some() && self.shadow.map.size != self.shadow.size {
            self.shadow.map = ShadowMap::new(gpu, self.shadow.size);
            self.rebind(gpu);
        }
        self.shadow.write_light(gpu);
    }

    /// Re-renders the shadow map in the next frame (a door or window leaf moved).
    pub fn invalidate_shadow(&mut self) {
        self.shadow.dirty = true;
    }

    /// How often the shadow map was rendered.
    pub fn shadow_renders(&self) -> u64 {
        self.shadow.renders
    }

    /// Whether the last frame rendered the shadow map.
    pub fn last_frame_rendered_shadow(&self) -> bool {
        self.shadow.last
    }

    /// Draws spot cones or not (quality presets, P5.3.2).
    pub fn set_cones(&mut self, on: bool) {
        self.glow.cones = on;
    }

    /// Draws the lamp glow or not (the editor's plan view has none, preview 4).
    pub fn set_glow(&mut self, on: bool) {
        self.glow.enabled = on;
    }

    /// Number of glow instances (quads and cones).
    pub fn glow_count(&self) -> u32 {
        self.glow.instances.len() as u32
    }

    /// The CPU copy of the glow instances (quad kinds first, then cones).
    pub fn glow_instances(&self) -> &[GlowInstance] {
        &self.glow.instances
    }

    /// Which slot each wall and floor uses (valid after `set_house`).
    pub fn slot_layout(&self) -> &crate::slots::SlotLayout {
        &self.slot_layout
    }

    /// Writes changed slot states; the changed rows go out in one texture write. No
    /// allocation.
    pub fn set_slot_states(&mut self, gpu: &GpuContext, changes: &[(u32, SlotState)]) {
        self.stage_slot_states(changes);
        self.flush_uploads(gpu);
    }

    /// Copies slot states into the CPU mirror and remembers the changed rows; nothing
    /// reaches the GPU before [`Self::flush_uploads`]. No allocation.
    pub fn stage_slot_states(&mut self, changes: &[(u32, SlotState)]) {
        for &(slot, st) in changes {
            if let Some(dst) = self.slots.states.get_mut(slot as usize) {
                *dst = st;
                self.pending_slot_rows =
                    Some(widen(self.pending_slot_rows, slot / slots::SLOT_ROW));
            }
        }
    }

    /// Whether staged instance or slot changes wait for [`Self::flush_uploads`].
    pub fn has_pending_uploads(&self) -> bool {
        self.pending_instances.is_some()
            || self.pending_slot_rows.is_some()
            || self.glow.pending.is_some()
            || self.lamps.is_dirty()
    }

    /// Writes everything staged since the last flush: one `write_buffer` for the changed
    /// instance span and one `write_texture` for the changed slot rows.
    pub fn flush_uploads(&mut self, gpu: &GpuContext) {
        if let (Some((a, b)), Some(buf)) = (self.pending_instances.take(), &self.instance_buf) {
            let (s, e) = (a as usize, (b as usize + 1).min(self.instances.len()));
            if s < e {
                let size = std::mem::size_of::<BlockInstance>() as u64;
                gpu.queue.write_buffer(
                    &buf.buffer,
                    a as u64 * size,
                    bytemuck::cast_slice(&self.instances[s..e]),
                );
            }
        }
        self.glow.flush(gpu);
        self.flush_lamps(gpu);
        if let Some((a, b)) = self.pending_slot_rows.take() {
            let rows = (self.slots.states.len() as u32).div_ceil(slots::SLOT_ROW);
            let end = (b + 1).min(rows);
            if a < end {
                self.slots.write_rows(gpu, a, end);
            }
        }
    }

    /// Greys the whole scene out (0 = normal, 1 = grey): controls are disabled while the
    /// connection is down (P2.1.6). Writes the uniform only when the value changes.
    pub fn set_desaturation(&mut self, gpu: &GpuContext, amount: f32) {
        let amount = if amount.is_finite() {
            amount.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if amount == self.desaturation {
            return;
        }
        self.desaturation = amount;
        self.write_params(gpu);
    }

    pub fn desaturation(&self) -> f32 {
        self.desaturation
    }

    /// Writes `params` of the colours uniform: the desaturation and the edge halo's
    /// strength (from the level and the theme, ADR 0077). Never called per frame.
    fn write_params(&mut self, gpu: &GpuContext) {
        self.edge_halo = edge_halo_strength(&self.quality, &self.palette);
        let offset = std::mem::offset_of!(ColorsUniform, params) as u64;
        gpu.queue.write_buffer(
            &self.colors.buffer,
            offset,
            bytemuck::bytes_of(&[self.desaturation, self.edge_halo, 0.0, 0.0]),
        );
    }

    /// The edge halo's strength the edges are drawn with: the theme's `edge_glow` where
    /// the level allows the halo, else 0 (ADR 0077).
    pub fn edge_halo(&self) -> f32 {
        self.edge_halo
    }

    fn rebind(&mut self, gpu: &GpuContext) {
        self.bind_group = make_bind_group(
            gpu,
            &self.bgl,
            BindParts {
                globals: &self.globals,
                colors: &self.colors,
                lamps: &self.lamps_buf,
                slots: &self.slots,
                heat: &self.heat,
                sampler: &self.heat_sampler,
                shadow: &self.shadow,
            },
        );
    }

    /// Tints the floors with `field` (P4.1.4), or stops tinting with `None`. Uploads only
    /// the layers that changed (a new size uploads all); never called per frame.
    pub fn set_heat_field(&mut self, gpu: &GpuContext, field: Option<&mut crate::heat::HeatField>) {
        let Some(field) = field else {
            if self.heat_on {
                self.heat_on = false;
                self.write_heat_params(gpu, [0.0; 4]);
            }
            return;
        };
        let (w, h) = field.size();
        let size = (w, h, field.layer_count() as u32);
        let mut layers = Vec::new();
        field.take_dirty_layers(&mut layers);
        if self.heat.size != size {
            self.heat = HeatTexture::new(gpu, size);
            self.rebind(gpu);
            layers = (0..size.2).collect();
        }
        for l in layers {
            self.heat.write_layer(gpu, l, field.layer(l as usize));
        }
        let (o, e) = (field.origin(), field.extent());
        self.heat_on = true;
        self.write_heat_params(gpu, [o.x, o.y, 1.0 / e.x, 1.0 / e.y]);
    }

    fn write_heat_params(&self, gpu: &GpuContext, heat: [f32; 4]) {
        gpu.queue.write_buffer(
            &self.colors.buffer,
            std::mem::offset_of!(ColorsUniform, heat) as u64,
            bytemuck::bytes_of(&heat),
        );
    }

    /// The current CPU copy of an instance.
    pub fn instance(&self, slot: u32) -> BlockInstance {
        self.instances[slot as usize]
    }

    /// Writes changed instances. Contiguous slots go out in one write; no allocation.
    pub fn update_instances(&mut self, gpu: &GpuContext, changes: &[(u32, BlockInstance)]) {
        self.stage_instances(changes);
        self.flush_uploads(gpu);
    }

    /// Copies instances into the CPU mirror and remembers the changed span; nothing reaches
    /// the GPU before [`Self::flush_uploads`]. No allocation.
    pub fn stage_instances(&mut self, changes: &[(u32, BlockInstance)]) {
        if self.instance_buf.is_none() {
            return;
        }
        for &(slot, inst) in changes {
            if let Some(dst) = self.instances.get_mut(slot as usize) {
                *dst = inst;
                self.pending_instances = Some(widen(self.pending_instances, slot));
                self.glow.stage(slot, &inst);
                self.lamps.stage(slot, &inst);
            }
        }
    }

    /// Records one 3D scene pass into the cached scene texture (P8.2.1). Follow with
    /// [`Renderer::present`] to blit onto the surface (UI-only frames call `present` alone).
    pub fn render(&mut self, gpu: &GpuContext, camera: &CameraUniform) -> wgpu::CommandBuffer {
        // viewport.z: the edge core in scene pixels, one CSS pixel at the display scale
        // and the render scale; viewport.w: the x-ray pass (ADR 0064)
        let mut cam = *camera;
        cam.viewport[2] = self.edge_width_px();
        cam.viewport[3] = if self.quality.xray { 1.0 } else { 0.0 };
        self.flush_lamps(gpu);
        gpu.queue
            .write_buffer(&self.globals.buffer, 0, bytemuck::bytes_of(&cam));
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.shadow.last = self.shadow.due();
        if self.shadow.last {
            self.record_shadow(&mut encoder);
            self.shadow.dirty = false;
            self.shadow.renders += 1;
        }
        let [r, g, b, a] = self.palette.background.map(f64::from);
        let scene_target = &self.scene.view;
        let (view, resolve) = match &self.targets.msaa_color {
            Some((_, msaa_view)) => (msaa_view, Some(scene_target)),
            None => (scene_target, None),
        };
        let mut calls = 0;
        // the theme's edge glow, at Ultra only (ADR 0056 addendum 2)
        let glow_edges =
            self.quality.edge_glow && self.palette.edge_glow > 0.0 && self.edges.is_some();
        self.edge_glow_drawn = glow_edges;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth.1,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        // SSAO reads it after the pass (Ultra)
                        store: if self.ssao.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            self.grid.draw(&mut pass);
            calls += 1;
            pass.set_pipeline(&self.pipes.wall);
            for c in &self.chunks {
                pass.set_vertex_buffer(0, c.vertices.buffer.slice(..));
                pass.set_index_buffer(c.indices.buffer.slice(..), c.format);
                pass.draw_indexed(0..c.count, 0, 0..1);
                calls += 1;
            }
            if let Some(buf) = &self.instance_buf {
                pass.set_pipeline(&self.pipes.block);
                pass.set_vertex_buffer(1, buf.buffer.slice(..));
                calls += self.draw_parts(&mut pass);
            }
            if let Some((buf, count)) = &self.edges {
                pass.set_pipeline(&self.pipes.edge);
                pass.set_vertex_buffer(0, buf.buffer.slice(..));
                pass.draw(0..6, 0..*count);
                calls += 1;
                if self.quality.xray {
                    pass.set_pipeline(&self.pipes.edge_hidden);
                    pass.draw(0..6, 0..*count);
                    calls += 1;
                }
                if glow_edges {
                    pass.set_pipeline(&self.pipes.edge_glow);
                    pass.draw(0..6, 0..*count);
                    calls += 1;
                }
            }
            calls += self.glow.draw(&mut pass);
        }
        if let Some(ssao) = &mut self.ssao {
            ssao.record(
                gpu,
                &mut encoder,
                &self.scene.view,
                glam::Mat4::from_cols_array_2d(&cam.view_proj),
                glam::Vec4::from(cam.eye).truncate(),
            );
            // three full-screen passes, counted by `ssao_runs`, not as scene draws
        }
        self.draw_calls = calls;
        self.scene_renders += 1;
        encoder.finish()
    }

    /// The last scene pass drew the theme's edge glow (Ultra with a glowing
    /// theme, ADR 0056).
    pub fn edge_glow_drawn(&self) -> bool {
        self.edge_glow_drawn
    }

    /// Blurs the cached scene under the glass `regions` (window pixels) into the backdrop
    /// texture (P8.2.2, preview 5). Runs only at High, only with glass on screen, and only
    /// when the scene was rendered or the regions changed since the last run; returns
    /// whether it ran. Record it before the UI pass that samples the backdrop.
    pub fn blur_backdrop(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        regions: &crate::blur::BlurRegions,
    ) -> bool {
        if self.blur.is_none()
            || regions.is_empty()
            || self.last_blur == Some((self.scene_renders, *regions))
        {
            return false;
        }
        // window pixels → scene texture pixels (fit and render scale)
        let scene = self.render_size();
        let sx = scene.0 as f32 / self.window.0.max(1) as f32;
        let sy = scene.1 as f32 / self.window.1.max(1) as f32;
        self.blur_scratch.clear();
        for r in regions.iter() {
            self.blur_scratch
                .push([r[0] * sx, r[1] * sy, r[2] * sx, r[3] * sy]);
        }
        if let Some(blur) = &mut self.blur {
            blur.record(encoder, &self.blur_scratch, scene);
        }
        self.blur_runs += 1;
        self.last_blur = Some((self.scene_renders, *regions));
        true
    }

    /// The edge core width in scene pixels: [`crate::scene::EDGE_CSS_PX`] at the display
    /// scale ([`Self::set_backdrop_scale`]) and the scene's render scale, at least 1 px
    /// (ADR 0064).
    pub fn edge_width_px(&self) -> f32 {
        let scene = self.render_size().0 as f32 / self.size().0.max(1) as f32;
        (crate::scene::EDGE_CSS_PX * self.backdrop_scale * scene).max(1.0)
    }

    /// The display scale (pixels per point) the backdrop blur radius and the edge width
    /// follow (points, not pixels; preview 5, ADR 0064). A change blurs again on the next
    /// [`Self::blur_backdrop`].
    pub fn set_backdrop_scale(&mut self, gpu: &GpuContext, pixels_per_point: f32) {
        self.backdrop_scale = pixels_per_point;
        if let Some(b) = &mut self.blur
            && b.set_scale(gpu, pixels_per_point)
        {
            self.last_blur = None;
        }
    }

    /// Blits the cached 3D scene onto `target` with a full-screen triangle (P8.2.1).
    pub fn present(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit"),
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
        pass.set_pipeline(&self.blit.pipeline);
        pass.set_bind_group(0, &self.scene.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// How often the SSAO (contact shadows) ran; `None` while it is off (ADR 0045, 0052).
    pub fn ssao_runs(&self) -> Option<u64> {
        self.ssao.as_ref().map(|s| s.runs())
    }

    /// How often the 3D scene was rendered into the scene cache (P8.2.1).
    pub fn scene_renders(&self) -> u64 {
        self.scene_renders
    }

    /// The cached scene colour view (input for the backdrop blur chain, P8.2.2).
    pub fn scene_view(&self) -> &wgpu::TextureView {
        &self.scene.view
    }

    /// The cached scene texture (tests and readback).
    pub fn scene_texture(&self) -> &wgpu::Texture {
        &self.scene.texture.texture
    }

    /// The ¼-size blurred backdrop view when quality enables backdrop blur (P8.2.2).
    pub fn backdrop_view(&self) -> Option<&wgpu::TextureView> {
        self.blur.as_ref().map(crate::blur::BlurChain::view)
    }

    /// The ¼-size blurred backdrop texture (tests and snapshots, P8.2.2).
    pub fn backdrop_texture(&self) -> Option<&wgpu::Texture> {
        self.blur.as_ref().map(crate::blur::BlurChain::texture)
    }

    /// The ¼-size blurred backdrop dimensions, if enabled (P8.2.2).
    pub fn backdrop_size(&self) -> Option<(u32, u32)> {
        self.blur.as_ref().map(crate::blur::BlurChain::size)
    }

    /// The `(half, quarter, eighth)` blur pyramid sizes, if enabled (P8.2.2).
    pub fn blur_level_sizes(&self) -> Option<[(u32, u32); 3]> {
        self.blur.as_ref().map(crate::blur::BlurChain::level_sizes)
    }

    /// Bumps whenever the backdrop texture view is created, resized or removed (P8.2.2).
    pub fn backdrop_revision(&self) -> u64 {
        self.backdrop_rev
    }

    /// How often the dual-Kawase blur chain ran (see [`Self::blur_backdrop`]).
    pub fn blur_runs(&self) -> u64 {
        self.blur_runs
    }

    /// The depth-only pass from the sun: walls, floors, ceiling slabs and blocks.
    fn record_shadow(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow.map.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.shadow.bind_group, &[]);
        pass.set_pipeline(&self.shadow.mesh_pipeline);
        for c in self.chunks.iter().chain(&self.shadow.ceiling) {
            pass.set_vertex_buffer(0, c.vertices.buffer.slice(..));
            pass.set_index_buffer(c.indices.buffer.slice(..), c.format);
            pass.draw_indexed(0..c.count, 0, 0..1);
        }
        if let Some(buf) = &self.instance_buf {
            pass.set_pipeline(&self.shadow.block_pipeline);
            pass.set_vertex_buffer(1, buf.buffer.slice(..));
            self.draw_parts(&mut pass);
        }
    }

    /// Draws every shape group from the atlas (vertex buffer 1 holds the instances);
    /// returns the draw calls. The vertex buffer is bound at each shape's offset, as
    /// WebGL2 has no base vertex.
    fn draw_parts(&self, pass: &mut wgpu::RenderPass<'_>) -> u32 {
        let n = self.instances.len() as u32;
        pass.set_index_buffer(
            self.atlas.indices.buffer.slice(..),
            wgpu::IndexFormat::Uint16,
        );
        let mut calls = 0;
        for (range, r) in &self.draws {
            let range = range.start.min(n)..range.end.min(n);
            if range.is_empty() {
                continue;
            }
            pass.set_vertex_buffer(0, self.atlas.vertices.buffer.slice(r.vertex_offset..));
            pass.draw_indexed(r.indices(), 0, range);
            calls += 1;
        }
        calls
    }

    /// The level of detail of the part shapes: Low at quality Low and Mobile.
    fn lod(&self) -> floorlight_house::shapes::Lod {
        if self.quality.low_lod {
            floorlight_house::shapes::Lod::Low
        } else {
            floorlight_house::shapes::Lod::High
        }
    }

    /// Resolves the scene's shape groups against the atlas; a kit shape missing from the
    /// atlas is skipped with a warning (never per frame: on a new house or level).
    fn resolve_draws(&mut self) {
        let lod = self.lod();
        self.draws.clear();
        for (shape, range) in &self.groups {
            match self.atlas.range(*shape, lod) {
                Some(r) => self.draws.push((range.clone(), r)),
                None if !range.is_empty() => {
                    tracing::warn!(?shape, "a kit shape is not in the mesh atlas; not drawn")
                }
                None => {}
            }
        }
    }

    /// The scene's geometry draws in the last frame (grid, walls, parts, edges, glow); the
    /// full-screen SSAO passes are not counted (see [`Self::ssao_runs`]).
    pub fn draw_calls_last_frame(&self) -> u32 {
        self.draw_calls
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    #[test]
    fn unit_cylinder_is_closed_and_outward() {
        let (v, i) = unit_cylinder(CYLINDER_SEGMENTS);
        assert_eq!(i.len() % 3, 0);
        assert!(i.iter().all(|&k| (k as usize) < v.len()));
        for t in i.chunks(3) {
            let p = |k: u16| Vec3::from_slice(&v[k as usize][..3]);
            let n = |k: u16| Vec3::from_slice(&v[k as usize][3..]);
            let face = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
            assert!(face.dot(n(t[0])) > 0.0, "CCW outward: {t:?}");
        }
        for vert in &v {
            let p = Vec3::from_slice(&vert[..3]);
            assert!(p.truncate().length() <= 0.5 + 1e-5 && p.z.abs() <= 0.5 + 1e-6);
        }
    }

    /// P8.2.3 (D16), preview 2: vertical wall faces are premixed as the mockup's
    /// `fill-opacity` does, in sRGB: `srgb(side) = mix(srgb(bg), srgb(wall), 0.18)`. A
    /// linear-space mix looked about 44 % bright instead of 18 %.
    #[test]
    fn wall_side_is_premixed() {
        fn srgb(l: f32) -> f32 {
            if l <= 0.003_130_8 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            }
        }
        let p = Palette {
            background: [0.0, 0.0, 0.0, 1.0],
            wall: [1.0, 0.5, 0.25, 1.0],
            ..Palette::blueprint_dark_placeholder()
        };
        let u = ColorsUniform::from(&p);
        for c in 0..3 {
            let want = 0.18 * srgb(p.wall[c]);
            assert!(
                (srgb(u.wall_side[c]) - want).abs() < 1e-4,
                "{c}: {:?}",
                u.wall_side
            );
        }
        assert_eq!(u.wall_side[3], 1.0);
        assert_eq!(u.glow, p.glow);
    }

    /// P9.2: the outdoor floor colour reaches the shaders, after the colours the uniform
    /// had before (the WGSL struct appends it).
    #[test]
    fn outdoor_floor_is_in_the_colours_uniform() {
        let p = Palette {
            outdoor_floor: [0.1, 0.3, 0.1, 1.0],
            ..Palette::blueprint_dark_placeholder()
        };
        let u = ColorsUniform::from(&p);
        assert_eq!(u.outdoor_floor, p.outdoor_floor);
        assert_eq!(
            std::mem::offset_of!(ColorsUniform, outdoor_floor),
            std::mem::offset_of!(ColorsUniform, glow) + 16
        );
        assert_eq!(std::mem::size_of::<ColorsUniform>() % 16, 0);
    }
}
