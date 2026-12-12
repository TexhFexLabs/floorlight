//! The wgpu surface on the Swift view's `CAMetalLayer` (ADR 0071).
#![allow(unsafe_code)]

use std::ffi::c_void;

/// A `CAMetalLayer` that Swift owns and keeps alive for the app's lifetime (the app holds
/// one Metal view; see `ios/Floorlight/MetalView.swift`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer(*mut c_void);

impl Layer {
    /// Wraps a layer pointer from Swift; `None` for a null pointer.
    ///
    /// # Safety
    /// `ptr` must point to a `CAMetalLayer` that stays alive, and is only used on the main
    /// thread, for as long as any surface created from it exists.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }
}

/// Creates a surface on `layer`.
///
/// # Errors
/// wgpu refuses the layer (no Metal backend, a wrong pointer type), or the target has no
/// Core Animation (the crate builds everywhere for tests and CI; it runs on Apple only).
pub fn create(instance: &wgpu::Instance, layer: Layer) -> Result<wgpu::Surface<'static>, String> {
    #[cfg(target_vendor = "apple")]
    {
        // SAFETY: `Layer::from_raw`'s contract: the pointer is a live `CAMetalLayer` that
        // outlives the surface and is used on the main thread only.
        unsafe {
            instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer.0))
                .map_err(|e| e.to_string())
        }
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = (instance, layer.0);
        Err("a CAMetalLayer surface needs an Apple target".to_owned())
    }
}
