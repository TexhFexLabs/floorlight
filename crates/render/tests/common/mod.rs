//! Shared by the GPU test binaries.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};

use floorlight_render::{GpuContext, GpuOptions};

static SHARED: OnceLock<Mutex<GpuContext>> = OnceLock::new();

fn shared() -> &'static Mutex<GpuContext> {
    SHARED.get_or_init(|| {
        let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default()))
            .expect("a GPU adapter for the headless tests");
        Mutex::new(gpu)
    })
}

/// One headless context per test binary, created on first use and never dropped, handed
/// to one test at a time. On lavapipe, creating and dropping devices in parallel test
/// threads while others rendered crashed the `pipelines` binary with SIGSEGV on CI (phase
/// 3 carry-over, plan Task 4.1.1). A test that panicked while holding it does not block
/// the others.
pub fn gpu() -> MutexGuard<'static, GpuContext> {
    shared().lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`gpu`] if no other test holds it right now.
#[allow(dead_code)]
pub fn try_gpu() -> Option<MutexGuard<'static, GpuContext>> {
    match shared().try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}
