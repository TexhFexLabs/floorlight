//! GPU device setup: adapter choice, Pi-capped limits, index format and MSAA detection.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::limits::cap_limits;
use crate::mem::GpuMemTracker;

/// Formats the renderer draws into besides the surface format.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Colour format of offscreen targets (snapshots, benchmarks).
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuOptions {
    /// Backends to try first. `WGPU_BACKEND` overrides this.
    pub backends: wgpu::Backends,
    /// Requested MSAA sample count (4 or 1); lowered to 1 when unsupported.
    pub msaa: u32,
    /// Use a software adapter.
    pub force_fallback: bool,
}

impl Default for GpuOptions {
    fn default() -> Self {
        Self {
            backends: wgpu::Backends::PRIMARY,
            msaa: 4,
            force_fallback: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuError {
    NoAdapter(String),
    Device(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(e) => write!(f, "no usable GPU adapter: {e}"),
            Self::Device(e) => write!(f, "cannot create the GPU device: {e}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Everything the renderer needs from the GPU.
#[derive(Debug)]
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// `DownlevelFlags::FULL_DRAW_INDEX_UINT32`: u32 indices are allowed. Otherwise u16.
    pub index_u32: bool,
    /// Effective MSAA sample count for [`Self::color_format`] plus the depth format.
    pub msaa: u32,
    /// The colour format MSAA was checked against.
    pub color_format: wgpu::TextureFormat,
    pub mem: GpuMemTracker,
    pub info: wgpu::AdapterInfo,
    /// Errors wgpu could not hand to an error scope, and device loss (quality Q-RENDER-1).
    pub health: Arc<GpuHealth>,
}

/// What the device's error handlers saw. wgpu's default handler panics on any uncaptured
/// error; ours logs and counts it, and the host restarts the GPU side on a lost device.
#[derive(Debug, Default)]
pub struct GpuHealth {
    errors: AtomicU64,
    lost: AtomicBool,
}

impl GpuHealth {
    /// Uncaptured wgpu errors so far.
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// Whether the device is lost; nothing drawn on it shows any more.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Installs the handlers on `device`.
    fn watch(self: &Arc<Self>, device: &wgpu::Device) {
        let health = Arc::clone(self);
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let n = health.errors.fetch_add(1, Ordering::Relaxed) + 1;
            // the first errors in full, then a reminder now and then: a broken pipeline
            // fails every frame
            if n <= 10 || n.is_power_of_two() {
                tracing::error!(count = n, %error, "uncaptured GPU error");
            }
        }));
        let health = Arc::clone(self);
        device.set_device_lost_callback(move |reason, message| {
            health.lost.store(true, Ordering::Relaxed);
            tracing::error!(?reason, %message, "GPU device lost");
        });
    }
}

/// An instance for the given backends (or `WGPU_BACKEND`), optionally with the window
/// system's display handle (needed for GL on Wayland/X11).
pub fn create_instance(
    backends: wgpu::Backends,
    display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
) -> wgpu::Instance {
    let mut desc = match display {
        Some(d) => wgpu::InstanceDescriptor::new_with_display_handle(d),
        None => wgpu::InstanceDescriptor::new_without_display_handle(),
    };
    desc.backends = backends;
    wgpu::Instance::new(desc.with_env())
}

/// The format the renderer draws in: the surface's sRGB format, or the sRGB view of its
/// first format. Browsers offer WebGPU canvases only as `bgra8unorm`/`rgba8unorm`; the
/// shaders write linear colour, so they draw through an sRGB view (see
/// [`surface_formats`]).
pub fn pick_color_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().map(|f| f.add_srgb_suffix()))
}

/// The surface's own format and its extra view formats for drawing in `color`.
pub fn surface_formats(
    color: wgpu::TextureFormat,
    supported: &[wgpu::TextureFormat],
) -> (wgpu::TextureFormat, Vec<wgpu::TextureFormat>) {
    if supported.contains(&color) {
        (color, Vec::new())
    } else {
        (color.remove_srgb_suffix(), vec![color])
    }
}

/// The highest sample count ≤ `requested` that both formats support (4 or 1).
pub fn supported_msaa(adapter: &wgpu::Adapter, color: wgpu::TextureFormat, requested: u32) -> u32 {
    if requested < 4 {
        return 1;
    }
    let ok = |f: wgpu::TextureFormat| {
        adapter
            .get_texture_format_features(f)
            .flags
            .sample_count_supported(4)
    };
    if ok(color) && ok(DEPTH_FORMAT) { 4 } else { 1 }
}

impl GpuContext {
    /// A context without a window (offscreen rendering, tests, benchmarks).
    pub async fn headless(opts: GpuOptions) -> Result<Self, GpuError> {
        match Self::try_backends(opts, opts.backends).await {
            Ok(ctx) => Ok(ctx),
            Err(first) if opts.backends != wgpu::Backends::GL => {
                tracing::warn!(error = %first, "primary GPU backends failed; trying GL");
                Self::try_backends(opts, wgpu::Backends::GL)
                    .await
                    .map_err(|_| first)
            }
            Err(e) => Err(e),
        }
    }

    async fn try_backends(opts: GpuOptions, backends: wgpu::Backends) -> Result<Self, GpuError> {
        let instance = create_instance(backends, None);
        Self::with_instance(instance, opts, None).await
    }

    /// A context on an existing instance, compatible with `surface` if given. The surface's
    /// preferred sRGB format decides the MSAA check.
    pub async fn with_instance(
        instance: wgpu::Instance,
        opts: GpuOptions,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, GpuError> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: opts.force_fallback,
                compatible_surface: surface,
                // No untrusted content: report the real limits.
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| GpuError::NoAdapter(e.to_string()))?;
        let info = adapter.get_info();
        let limits = cap_limits(&adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("floorlight"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await
            .map_err(|e| GpuError::Device(e.to_string()))?;
        let health = Arc::new(GpuHealth::default());
        health.watch(&device);
        let index_u32 = adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::FULL_DRAW_INDEX_UINT32);
        let color_format = surface
            .and_then(|s| pick_color_format(&s.get_capabilities(&adapter).formats))
            .unwrap_or(OFFSCREEN_FORMAT);
        let msaa = supported_msaa(&adapter, color_format, opts.msaa);
        tracing::info!(adapter = %info.name, backend = ?info.backend, driver = %info.driver, msaa, index_u32, "GPU ready");
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            index_u32,
            msaa,
            color_format,
            mem: GpuMemTracker::new(),
            info,
            health,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P3.3.1: a WebGPU canvas without an sRGB format still draws in sRGB, through a view.
    #[test]
    fn non_srgb_surfaces_draw_through_an_srgb_view() {
        use wgpu::TextureFormat::*;
        assert_eq!(
            pick_color_format(&[Bgra8Unorm, Bgra8UnormSrgb]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(
            pick_color_format(&[Bgra8Unorm, Rgba8Unorm]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(pick_color_format(&[]), None);
        assert_eq!(
            surface_formats(Bgra8UnormSrgb, &[Bgra8UnormSrgb]),
            (Bgra8UnormSrgb, vec![])
        );
        assert_eq!(
            surface_formats(Bgra8UnormSrgb, &[Bgra8Unorm]),
            (Bgra8Unorm, vec![Bgra8UnormSrgb])
        );
    }
}
