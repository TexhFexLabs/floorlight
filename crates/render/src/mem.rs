//! GPU memory accounting: every buffer and texture the renderer creates goes through these
//! wrappers, so the HUD and the bench report know how much GPU memory floorlight uses.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wgpu::util::DeviceExt;

#[derive(Debug, Default)]
struct Counters {
    total: AtomicU64,
    peak: AtomicU64,
    live: AtomicU64,
}

/// Sums the bytes of all live tracked GPU resources. Cheap to clone (shared counters,
/// atomics only: no locks).
#[derive(Clone, Debug, Default)]
pub struct GpuMemTracker(Arc<Counters>);

impl GpuMemTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an allocation; the returned token subtracts it again when dropped.
    pub fn track(&self, bytes: u64) -> GpuAllocation {
        self.on_create(bytes);
        GpuAllocation {
            tracker: self.clone(),
            bytes,
        }
    }

    pub fn on_create(&self, bytes: u64) {
        let now = self.0.total.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.0.peak.fetch_max(now, Ordering::Relaxed);
        self.0.live.fetch_add(1, Ordering::Relaxed);
    }

    pub fn on_drop(&self, bytes: u64) {
        self.0.total.fetch_sub(bytes, Ordering::Relaxed);
        self.0.live.fetch_sub(1, Ordering::Relaxed);
    }

    /// Bytes currently allocated.
    pub fn total(&self) -> u64 {
        self.0.total.load(Ordering::Relaxed)
    }

    /// Highest `total` seen.
    pub fn peak(&self) -> u64 {
        self.0.peak.load(Ordering::Relaxed)
    }

    pub fn live_allocations(&self) -> u64 {
        self.0.live.load(Ordering::Relaxed)
    }
}

/// RAII token for one tracked allocation.
#[derive(Debug)]
pub struct GpuAllocation {
    tracker: GpuMemTracker,
    bytes: u64,
}

impl GpuAllocation {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for GpuAllocation {
    fn drop(&mut self) {
        self.tracker.on_drop(self.bytes);
    }
}

/// Estimated size of a texture: all mip levels, layers and samples.
pub fn texture_bytes(desc: &wgpu::TextureDescriptor<'_>) -> u64 {
    let bpp = u64::from(desc.format.block_copy_size(None).unwrap_or(4));
    let (bw, bh) = desc.format.block_dimensions();
    let layers = u64::from(desc.size.depth_or_array_layers.max(1));
    let mut total = 0;
    for level in 0..desc.mip_level_count.max(1) {
        let w = u64::from((desc.size.width >> level).max(1).div_ceil(bw));
        let h = u64::from((desc.size.height >> level).max(1).div_ceil(bh));
        total += w * h * bpp;
    }
    total * layers * u64::from(desc.sample_count.max(1))
}

/// A buffer whose size is counted by a [`GpuMemTracker`].
#[derive(Debug)]
pub struct TrackedBuffer {
    pub buffer: wgpu::Buffer,
    _alloc: GpuAllocation,
}

impl TrackedBuffer {
    pub fn new(
        device: &wgpu::Device,
        desc: &wgpu::BufferDescriptor<'_>,
        mem: &GpuMemTracker,
    ) -> Self {
        Self {
            buffer: device.create_buffer(desc),
            _alloc: mem.track(desc.size),
        }
    }

    pub fn with_data(
        device: &wgpu::Device,
        label: &str,
        usage: wgpu::BufferUsages,
        data: &[u8],
        mem: &GpuMemTracker,
    ) -> Self {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: data,
            usage,
        });
        Self {
            _alloc: mem.track(buffer.size()),
            buffer,
        }
    }

    pub fn size(&self) -> u64 {
        self.buffer.size()
    }
}

/// A texture whose estimated size is counted by a [`GpuMemTracker`].
#[derive(Debug)]
pub struct TrackedTexture {
    pub texture: wgpu::Texture,
    _alloc: GpuAllocation,
}

impl TrackedTexture {
    pub fn new(
        device: &wgpu::Device,
        desc: &wgpu::TextureDescriptor<'_>,
        mem: &GpuMemTracker,
    ) -> Self {
        Self {
            texture: device.create_texture(desc),
            _alloc: mem.track(texture_bytes(desc)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(
        w: u32,
        h: u32,
        mips: u32,
        samples: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureDescriptor<'static> {
        wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }
    }

    #[test]
    fn tracker_sums_and_subtracts() {
        let t = GpuMemTracker::new();
        let a = t.track(1000);
        let b = t.track(24);
        assert_eq!(t.total(), 1024);
        assert_eq!(t.peak(), 1024);
        drop(a);
        assert_eq!(t.total(), 24);
        drop(b);
        assert_eq!(t.total(), 0);
        assert_eq!(t.peak(), 1024);
        assert_eq!(t.live_allocations(), 0);
    }

    #[test]
    fn tracker_is_shared_across_threads() {
        let t = GpuMemTracker::new();
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let t = t.clone();
                std::thread::spawn(move || (0..100).map(|_| t.track(10)).collect::<Vec<_>>())
            })
            .collect();
        let allocs: Vec<_> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect();
        assert_eq!(t.total(), 4000);
        drop(allocs);
        assert_eq!(t.total(), 0);
    }

    #[test]
    fn texture_bytes_counts_mips_and_samples() {
        use wgpu::TextureFormat::{Depth32Float, Rgba8UnormSrgb};
        assert_eq!(
            texture_bytes(&tex(256, 128, 1, 1, Rgba8UnormSrgb)),
            256 * 128 * 4
        );
        assert_eq!(
            texture_bytes(&tex(1920, 1080, 1, 4, Rgba8UnormSrgb)),
            1920 * 1080 * 4 * 4
        );
        assert_eq!(
            texture_bytes(&tex(1920, 1080, 1, 4, Depth32Float)),
            1920 * 1080 * 4 * 4
        );
        // 4x4 → 2x2 → 1x1
        assert_eq!(
            texture_bytes(&tex(4, 4, 3, 1, Rgba8UnormSrgb)),
            (16 + 4 + 1) * 4
        );
    }
}
