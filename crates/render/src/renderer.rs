//! The renderer: walls and floors, instanced blocks, and screen-space edge lines.

use bytemuck::{Pod, Zeroable};
use floorlight_house::{HouseGeometry, Mesh};
use glam::Vec3;

use crate::gpu::{DEPTH_FORMAT, GpuContext};
use crate::mem::{TrackedBuffer, TrackedTexture};
use crate::scene::{
    BlockInstance, CameraUniform, EdgeInstance, MeshVertex, Palette, SceneHandles, edge_instances,
    index_chunks, scene_mesh,
};

/// Colours used by the shaders (second uniform).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct ColorsUniform {
    wall: [f32; 4],
    floor: [f32; 4],
    edge: [f32; 4],
    unused: [f32; 4],
}

impl From<&Palette> for ColorsUniform {
    fn from(p: &Palette) -> Self {
        Self {
            wall: p.wall,
            floor: p.floor,
            edge: p.edge,
            unused: [0.0; 4],
        }
    }
}

struct MeshChunk {
    vertices: TrackedBuffer,
    indices: TrackedBuffer,
    count: u32,
    format: wgpu::IndexFormat,
}

struct Targets {
    size: (u32, u32),
    msaa_color: Option<(TrackedTexture, wgpu::TextureView)>,
    depth: (TrackedTexture, wgpu::TextureView),
}

/// Draws one house. Create once, then `set_house`, then `render` per frame.
pub struct Renderer {
    color_format: wgpu::TextureFormat,
    msaa: u32,
    palette: Palette,
    globals: TrackedBuffer,
    _colors: TrackedBuffer,
    bind_group: wgpu::BindGroup,
    wall_pipeline: wgpu::RenderPipeline,
    block_pipeline: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    cube_vertices: TrackedBuffer,
    cube_indices: TrackedBuffer,
    cube_index_count: u32,
    instances: Vec<BlockInstance>,
    instance_buf: Option<TrackedBuffer>,
    chunks: Vec<MeshChunk>,
    edges: Option<(TrackedBuffer, u32)>,
    targets: Targets,
    draw_calls: u32,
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
fn unit_cube() -> (Vec<[f32; 6]>, Vec<u16>) {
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

const MESH_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
const CUBE_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
const INSTANCE_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
];
const EDGE_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];

struct PipelineSpec<'a> {
    label: &'a str,
    body: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    cull: Option<wgpu::Face>,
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
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: spec.buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: spec.cull,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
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
                    blend: None,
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
    Targets {
        size,
        msaa_color: (msaa > 1).then(|| tex("msaa colour", format)),
        depth: tex("depth", DEPTH_FORMAT),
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
            bytemuck::bytes_of(&ColorsUniform::from(&palette)),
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
                    entry(1, wgpu::ShaderStages::FRAGMENT),
                ],
            });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: colors.buffer.as_entire_binding(),
                },
            ],
        });
        let layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("floorlight"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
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
            &layout,
            color_format,
            msaa,
            &PipelineSpec {
                label: "walls",
                body: include_str!("shaders/walls.wgsl"),
                buffers: &[Some(mesh_layout)],
                cull: Some(wgpu::Face::Back),
            },
        );
        let block_pipeline = pipeline(
            gpu,
            &layout,
            color_format,
            msaa,
            &PipelineSpec {
                label: "blocks",
                body: include_str!("shaders/blocks.wgsl"),
                buffers: &[Some(cube_layout), Some(instance_layout)],
                cull: Some(wgpu::Face::Back),
            },
        );
        let edge_pipeline = pipeline(
            gpu,
            &layout,
            color_format,
            msaa,
            &PipelineSpec {
                label: "edges",
                body: include_str!("shaders/edges.wgsl"),
                buffers: &[Some(edge_layout)],
                cull: None,
            },
        );
        let (cube_v, cube_i) = unit_cube();
        let cube_vertices = TrackedBuffer::with_data(
            &gpu.device,
            "cube vertices",
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&cube_v),
            &gpu.mem,
        );
        let cube_indices = TrackedBuffer::with_data(
            &gpu.device,
            "cube indices",
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&cube_i),
            &gpu.mem,
        );
        Self {
            color_format,
            msaa,
            palette,
            globals,
            _colors: colors,
            bind_group,
            wall_pipeline,
            block_pipeline,
            edge_pipeline,
            cube_vertices,
            cube_indices,
            cube_index_count: cube_i.len() as u32,
            instances: Vec::new(),
            instance_buf: None,
            chunks: Vec::new(),
            edges: None,
            targets: make_targets(gpu, color_format, msaa, size),
            draw_calls: 0,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.targets.size
    }

    pub fn msaa(&self) -> u32 {
        self.msaa
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Recreates the render targets. A 0 × 0 size (minimised window) is ignored and the
    /// renderer stays valid.
    pub fn resize(&mut self, gpu: &GpuContext, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || size == self.targets.size {
            return;
        }
        self.targets = make_targets(gpu, self.color_format, self.msaa, size);
    }

    /// Uploads a house: wall/floor meshes, edges and one block instance per object.
    pub fn set_house(
        &mut self,
        gpu: &GpuContext,
        geo: &HouseGeometry,
        objects: &[(floorlight_house::ObjectId, BlockInstance)],
    ) -> SceneHandles {
        let mesh = scene_mesh(geo);
        self.chunks = index_chunks(&mesh, gpu.index_u32)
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
            .collect();
        let edges = edge_instances(geo);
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
        self.instances = objects.iter().map(|(_, i)| *i).collect();
        self.instance_buf = (!self.instances.is_empty()).then(|| {
            TrackedBuffer::with_data(
                &gpu.device,
                "instances",
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                bytemuck::cast_slice(&self.instances),
                &gpu.mem,
            )
        });
        SceneHandles {
            instance_of: objects
                .iter()
                .enumerate()
                .map(|(i, (id, _))| (id.clone(), i as u32))
                .collect(),
        }
    }

    /// The current CPU copy of an instance.
    pub fn instance(&self, slot: u32) -> BlockInstance {
        self.instances[slot as usize]
    }

    /// Writes changed instances. Contiguous slots go out in one write; no allocation.
    pub fn update_instances(&mut self, gpu: &GpuContext, changes: &[(u32, BlockInstance)]) {
        let Some(buf) = &self.instance_buf else {
            return;
        };
        for &(slot, inst) in changes {
            if let Some(dst) = self.instances.get_mut(slot as usize) {
                *dst = inst;
            }
        }
        let size = std::mem::size_of::<BlockInstance>() as u64;
        let mut i = 0;
        while i < changes.len() {
            let start = changes[i].0;
            let mut end = start;
            while i + 1 < changes.len() && changes[i + 1].0 == end + 1 {
                i += 1;
                end += 1;
            }
            let (s, e) = (start as usize, (end as usize + 1).min(self.instances.len()));
            if s < e {
                gpu.queue.write_buffer(
                    &buf.buffer,
                    start as u64 * size,
                    bytemuck::cast_slice(&self.instances[s..e]),
                );
            }
            i += 1;
        }
    }

    /// Records one frame into `target` (which must have this renderer's colour format and
    /// size).
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        target: &wgpu::TextureView,
        camera: &CameraUniform,
    ) -> wgpu::CommandBuffer {
        gpu.queue
            .write_buffer(&self.globals.buffer, 0, bytemuck::bytes_of(camera));
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let [r, g, b, a] = self.palette.background.map(f64::from);
        let (view, resolve) = match &self.targets.msaa_color {
            Some((_, msaa_view)) => (msaa_view, Some(target)),
            None => (target, None),
        };
        let mut calls = 0;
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
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.wall_pipeline);
            for c in &self.chunks {
                pass.set_vertex_buffer(0, c.vertices.buffer.slice(..));
                pass.set_index_buffer(c.indices.buffer.slice(..), c.format);
                pass.draw_indexed(0..c.count, 0, 0..1);
                calls += 1;
            }
            if let Some(buf) = &self.instance_buf {
                pass.set_pipeline(&self.block_pipeline);
                pass.set_vertex_buffer(0, self.cube_vertices.buffer.slice(..));
                pass.set_vertex_buffer(1, buf.buffer.slice(..));
                pass.set_index_buffer(
                    self.cube_indices.buffer.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                pass.draw_indexed(0..self.cube_index_count, 0, 0..self.instances.len() as u32);
                calls += 1;
            }
            if let Some((buf, count)) = &self.edges {
                pass.set_pipeline(&self.edge_pipeline);
                pass.set_vertex_buffer(0, buf.buffer.slice(..));
                pass.draw(0..6, 0..*count);
                calls += 1;
            }
        }
        self.draw_calls = calls;
        encoder.finish()
    }

    pub fn draw_calls_last_frame(&self) -> u32 {
        self.draw_calls
    }
}
