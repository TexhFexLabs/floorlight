//! Offscreen rendering into images and tolerant snapshot comparison (feature `offscreen`).
//!
//! References live in `crates/render/tests/snapshots/<name>.<adapter>.png`, one set per
//! adapter class (`lavapipe` for CI and Docker, `metal` for macOS), because rasterisation
//! differs slightly between drivers. `UPDATE_SNAPSHOTS=1` rewrites them.

use std::path::{Path, PathBuf};

use glam::Vec3;
use image::RgbaImage;

use crate::gpu::{GpuContext, OFFSCREEN_FORMAT};
use crate::renderer::Renderer;
use crate::scene::{CameraUniform, look_at_view_proj};

/// A pixel differs when any channel differs by more than this.
pub const CHANNEL_TOLERANCE: u8 = 8;
/// A snapshot fails when more than this fraction of pixels differ.
pub const MAX_DIFF_FRACTION: f64 = 0.02;

/// Renders one frame offscreen at `size` and reads it back.
pub fn render_offscreen(
    gpu: &GpuContext,
    renderer: &mut Renderer,
    camera: &CameraUniform,
    size: (u32, u32),
) -> RgbaImage {
    renderer.resize(gpu, size);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let frame = renderer.render(gpu, &view, camera);
    let row = size.0 * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded) * u64::from(size.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.1),
            },
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([frame, enc.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map readback buffer"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("GPU poll");
    let data = slice.get_mapped_range().expect("mapped readback range");
    let mut pixels = Vec::with_capacity((row * size.1) as usize);
    for y in 0..size.1 as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    readback.unmap();
    RgbaImage::from_raw(size.0, size.1, pixels).expect("pixel buffer matches the size")
}

/// The fixed snapshot camera: yaw 45°, pitch 55°, framing the box `min…max`.
pub fn iso_camera(min: Vec3, max: Vec3, size: (u32, u32)) -> CameraUniform {
    let (yaw, pitch) = (45f32.to_radians(), 55f32.to_radians());
    let fov = 45f32.to_radians();
    let centre = (min + max) * 0.5;
    let radius = (max - min).length() * 0.5;
    let dist = radius / (fov * 0.5).sin() * 1.05;
    let dir = Vec3::new(
        -yaw.cos() * pitch.cos(),
        -yaw.sin() * pitch.cos(),
        pitch.sin(),
    );
    let eye = centre + dir * dist;
    let aspect = size.0 as f32 / size.1 as f32;
    CameraUniform::new(
        look_at_view_proj(eye, centre, fov, aspect, 0.1, dist * 4.0),
        eye,
        size,
    )
}

/// Which reference set applies to this adapter.
pub fn adapter_key(gpu: &GpuContext) -> &'static str {
    match (gpu.info.backend, gpu.info.device_type) {
        (wgpu::Backend::Vulkan, wgpu::DeviceType::Cpu) => "lavapipe",
        (wgpu::Backend::Metal, _) => "metal",
        (wgpu::Backend::Vulkan, _) => "vulkan",
        (wgpu::Backend::Gl, _) => "gl",
        _ => "other",
    }
}

/// Result of comparing two images.
#[derive(Debug)]
pub struct Comparison {
    pub differing: u64,
    pub total: u64,
    /// Red where pixels differ, a dimmed copy of the expected image elsewhere.
    pub diff: RgbaImage,
}

impl Comparison {
    pub fn fraction(&self) -> f64 {
        self.differing as f64 / self.total.max(1) as f64
    }

    pub fn passes(&self) -> bool {
        self.fraction() <= MAX_DIFF_FRACTION
    }
}

/// Compares two images of the same size pixel by pixel.
pub fn compare(actual: &RgbaImage, expected: &RgbaImage) -> Comparison {
    assert_eq!(
        actual.dimensions(),
        expected.dimensions(),
        "snapshot size changed"
    );
    let mut diff = RgbaImage::new(actual.width(), actual.height());
    let mut differing = 0;
    for ((a, e), d) in actual
        .pixels()
        .zip(expected.pixels())
        .zip(diff.pixels_mut())
    {
        let off =
            a.0.iter()
                .zip(e.0.iter())
                .any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE);
        if off {
            differing += 1;
            *d = image::Rgba([255, 0, 0, 255]);
        } else {
            *d = image::Rgba([e[0] / 3, e[1] / 3, e[2] / 3, 255]);
        }
    }
    Comparison {
        differing,
        total: u64::from(actual.width()) * u64::from(actual.height()),
        diff,
    }
}

fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

fn failure_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/snapshots")
}

/// Outcome of [`check_snapshot`].
#[derive(Debug, PartialEq)]
pub enum SnapshotOutcome {
    Matches {
        fraction: f64,
    },
    Updated,
    /// No reference for this adapter class: nothing to compare.
    NoReference {
        path: PathBuf,
    },
    Differs {
        fraction: f64,
        actual: PathBuf,
        diff: PathBuf,
    },
}

/// Compares `image` with the stored reference `<name>.<adapter>.png`. With
/// `UPDATE_SNAPSHOTS=1` it writes the reference instead. On a mismatch, the actual image
/// and a diff go to `target/snapshots/`.
pub fn check_snapshot(name: &str, key: &str, image: &RgbaImage) -> SnapshotOutcome {
    let reference = snapshot_dir().join(format!("{name}.{key}.png"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(snapshot_dir()).expect("create snapshot dir");
        image.save(&reference).expect("write snapshot");
        return SnapshotOutcome::Updated;
    }
    let Ok(expected) = image::open(&reference) else {
        return SnapshotOutcome::NoReference { path: reference };
    };
    let cmp = compare(image, &expected.to_rgba8());
    if cmp.passes() {
        return SnapshotOutcome::Matches {
            fraction: cmp.fraction(),
        };
    }
    std::fs::create_dir_all(failure_dir()).expect("create target/snapshots");
    let actual = failure_dir().join(format!("{name}.{key}.actual.png"));
    let diff = failure_dir().join(format!("{name}.{key}.diff.png"));
    image.save(&actual).expect("write actual");
    cmp.diff.save(&diff).expect("write diff");
    SnapshotOutcome::Differs {
        fraction: cmp.fraction(),
        actual,
        diff,
    }
}
