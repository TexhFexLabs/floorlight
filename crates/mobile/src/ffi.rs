//! The C ABI for the Swift host (ADR 0071), declared in `ios/Floorlight/Bridge/floorlight.h`
//! (a test keeps the two in step). This is the crate's only `unsafe` besides `surface`.
//!
//! Rules for the caller (Swift):
//! - every `fl_app_*` call happens on the main thread, with the pointer `fl_app_new`
//!   returned, until `fl_app_free`
//! - strings are NUL-terminated UTF-8 and only borrowed for the call
//! - the callbacks' `wake` may be called from any thread; it must post `fl_app_wake` to
//!   the main thread. All other callbacks are called on the main thread, inside a call
//!   into Rust.
//!
//! A panic inside an `extern "C"` function aborts the process (Rust 2024), never unwinds
//! into Swift.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, Once};

use crate::app::MobileApp;
use crate::config::StartConfig;
use crate::keys::{KeyboardMode, NativeKey};
use crate::lifecycle::Phase;
use crate::platform::{Platform, ScanKind};
use crate::surface::Layer;
use crate::touch::TouchPhase;

/// The Swift callbacks. `ctx` is passed back unchanged.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FlCallbacks {
    pub ctx: *mut c_void,
    pub request_redraw: Option<extern "C" fn(ctx: *mut c_void)>,
    pub wake: Option<extern "C" fn(ctx: *mut c_void)>,
    pub set_keyboard: Option<extern "C" fn(ctx: *mut c_void, mode: u32)>,
    pub save_credentials: Option<extern "C" fn(ctx: *mut c_void, json: *const c_char)>,
    pub open_url: Option<extern "C" fn(ctx: *mut c_void, url: *const c_char)>,
    pub copy_text: Option<extern "C" fn(ctx: *mut c_void, text: *const c_char)>,
    pub request_scan: Option<extern "C" fn(ctx: *mut c_void, kind: u32)>,
}

/// [`Platform`] through the callbacks.
struct FfiPlatform(FlCallbacks);

// SAFETY: the callbacks are plain C function pointers; `ctx` is only handed back to them.
// The header's contract makes `wake` callable from any thread and confines the others to
// the main thread, where Rust calls them (inside a call from Swift).
unsafe impl Send for FfiPlatform {}
// SAFETY: as above; Rust never dereferences `ctx`.
unsafe impl Sync for FfiPlatform {}

impl FfiPlatform {
    fn with_str(&self, f: Option<extern "C" fn(*mut c_void, *const c_char)>, s: &str) {
        if let (Some(f), Ok(c)) = (f, CString::new(s)) {
            f(self.0.ctx, c.as_ptr());
        }
    }
}

impl Platform for FfiPlatform {
    fn request_redraw(&self) {
        if let Some(f) = self.0.request_redraw {
            f(self.0.ctx);
        }
    }

    fn wake(&self) {
        if let Some(f) = self.0.wake {
            f(self.0.ctx);
        }
    }

    fn set_keyboard(&self, mode: KeyboardMode) {
        if let Some(f) = self.0.set_keyboard {
            f(self.0.ctx, mode as u32);
        }
    }

    fn save_credentials(&self, json: Option<&str>) {
        match json {
            Some(j) => self.with_str(self.0.save_credentials, j),
            None => {
                if let Some(f) = self.0.save_credentials {
                    f(self.0.ctx, std::ptr::null());
                }
            }
        }
    }

    fn open_url(&self, url: &str) {
        self.with_str(self.0.open_url, url);
    }

    fn copy_text(&self, text: &str) {
        self.with_str(self.0.copy_text, text);
    }

    fn request_scan(&self, kind: ScanKind) {
        if let Some(f) = self.0.request_scan {
            f(self.0.ctx, kind as u32);
        }
    }
}

/// The opaque app handle.
pub struct FlApp(MobileApp);

static LOGGING: Once = Once::new();

/// # Safety
/// `s` is null or a NUL-terminated string valid for the call.
unsafe fn str_arg<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    unsafe { CStr::from_ptr(s) }.to_str().ok()
}

/// # Safety
/// `app` is null or a pointer from [`fl_app_new`] not yet freed, used on the main thread.
unsafe fn app_mut<'a>(app: *mut FlApp) -> Option<&'a mut MobileApp> {
    // SAFETY: the caller's contract; the main thread is the only user, so no alias.
    unsafe { app.as_mut() }.map(|a| &mut a.0)
}

/// Starts the app. `config_json`: see `StartConfig`. Returns null on a bad configuration
/// (logged).
///
/// # Safety
/// `config_json` is a NUL-terminated string; see the module docs for the callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_new(
    config_json: *const c_char,
    callbacks: FlCallbacks,
) -> *mut FlApp {
    LOGGING.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .try_init();
    });
    // SAFETY: the caller's contract.
    let Some(json) = (unsafe { str_arg(config_json) }) else {
        tracing::error!("fl_app_new: no configuration");
        return std::ptr::null_mut();
    };
    let cfg = match StartConfig::parse(json) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "fl_app_new");
            return std::ptr::null_mut();
        }
    };
    match MobileApp::new(&cfg, Arc::new(FfiPlatform(callbacks))) {
        Ok(app) => Box::into_raw(Box::new(FlApp(app))),
        Err(e) => {
            tracing::error!(error = %e, "fl_app_new");
            std::ptr::null_mut()
        }
    }
}

/// Stops the app (the hub link is closed and joined).
///
/// # Safety
/// `app` is null or a pointer from [`fl_app_new`] that is not used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_free(app: *mut FlApp) {
    if !app.is_null() {
        // SAFETY: the caller's contract: the box from `fl_app_new`, freed once.
        drop(unsafe { Box::from_raw(app) });
    }
}

/// The view's `CAMetalLayer` with its drawable size in pixels and the screen scale. The
/// first call creates the GPU; later calls resize.
///
/// # Safety
/// `app` as in [`fl_app_free`]'s contract (not freed); `layer` is a `CAMetalLayer` that
/// stays alive until `fl_app_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_attach_layer(
    app: *mut FlApp,
    layer: *mut c_void,
    width_px: u32,
    height_px: u32,
    scale: f64,
) {
    // SAFETY: the caller's contract.
    let (Some(app), Some(layer)) = (unsafe { app_mut(app) }, unsafe { Layer::from_raw(layer) })
    else {
        return;
    };
    app.attach(layer, (width_px, height_px), scale);
}

/// The drawable's new size in pixels, and the screen scale.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_resize(app: *mut FlApp, width_px: u32, height_px: u32, scale: f64) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.resize((width_px, height_px), scale);
    }
}

/// The safe-area insets in points.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_insets(
    app: *mut FlApp,
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.set_insets(top, right, bottom, left);
    }
}

/// The system keyboard's height over the view in points (0 when hidden).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_keyboard_inset(app: *mut FlApp, bottom: f32) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.set_keyboard_inset(bottom);
    }
}

/// Draws a frame (from the display link). Returns whether another frame is wanted; on
/// `false` Swift pauses the display link until `request_redraw`.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_frame(app: *mut FlApp) -> bool {
    // SAFETY: the caller's contract.
    unsafe { app_mut(app) }.is_some_and(MobileApp::frame)
}

/// One touch: a stable id per finger, its phase (`FL_TOUCH_*`), the position in points.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_touch(app: *mut FlApp, id: u64, phase: u32, x: f32, y: f32) {
    // SAFETY: the caller's contract.
    if let (Some(app), Some(phase)) = (unsafe { app_mut(app) }, TouchPhase::from_raw(phase)) {
        app.touch(id, phase, x, y);
    }
}

/// Text typed on the system keyboard.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread; `utf8` is a
/// NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_text(app: *mut FlApp, utf8: *const c_char) {
    // SAFETY: the caller's contract.
    if let (Some(app), Some(t)) = (unsafe { app_mut(app) }, unsafe { str_arg(utf8) }) {
        app.text(t);
    }
}

/// A special key of the system keyboard (`FL_KEY_*`).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_key(app: *mut FlApp, key: u32) {
    // SAFETY: the caller's contract.
    if let (Some(app), Some(k)) = (unsafe { app_mut(app) }, NativeKey::from_raw(key)) {
        app.key(k);
    }
}

/// Messages are waiting (the main-thread side of the `wake` callback).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_wake(app: *mut FlApp) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.wake();
    }
}

/// The time from [`fl_app_next_wake_ms`] was reached.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_timer(app: *mut FlApp) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.timer();
    }
}

/// Milliseconds until `fl_app_timer` is due, `-1` for none. Ask after every call.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_next_wake_ms(app: *mut FlApp) -> i64 {
    // SAFETY: the caller's contract.
    unsafe { app_mut(app) }
        .and_then(|a| a.next_wake_in_ms())
        .map_or(-1, |ms| i64::try_from(ms).unwrap_or(i64::MAX))
}

/// The scene phase (`FL_PHASE_*`).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_phase(app: *mut FlApp, phase: u32) {
    // SAFETY: the caller's contract.
    if let (Some(app), Some(p)) = (unsafe { app_mut(app) }, Phase::from_raw(phase)) {
        app.set_phase(p);
    }
}

/// A `floorlight://` deep link (ADR 0073). Returns whether it was understood.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread; `url` is a
/// NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_open_url(app: *mut FlApp, url: *const c_char) -> bool {
    // SAFETY: the caller's contract.
    match (unsafe { app_mut(app) }, unsafe { str_arg(url) }) {
        (Some(app), Some(u)) => app.open_url(u).is_some(),
        _ => false,
    }
}

/// A native scanner's result (`FL_SCAN_*`): the QR payload, or RoomPlan's
/// `CapturedStructure` JSON.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread; `bytes` points to
/// `len` readable bytes (or is null with `len` 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_scanned(app: *mut FlApp, kind: u32, bytes: *const u8, len: usize) {
    let kind = match kind {
        0 => ScanKind::PairingQr,
        1 => ScanKind::Room,
        _ => return,
    };
    let data: &[u8] = if bytes.is_null() || len == 0 {
        &[]
    } else {
        // SAFETY: the caller's contract: `len` readable bytes.
        unsafe { std::slice::from_raw_parts(bytes, len) }
    };
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.scanned(kind, data);
    }
}

/// Whether the device has a camera (offer the QR scanner).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_can_scan(app: *mut FlApp, can_scan: bool) {
    // SAFETY: the caller's contract.
    if let Some(app) = unsafe { app_mut(app) } {
        app.set_can_scan(can_scan);
    }
}

/// The version of the Rust core (static string).
#[unsafe(no_mangle)]
pub extern "C" fn fl_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}
