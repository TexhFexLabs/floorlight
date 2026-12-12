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
//! - a callback must not call back into Rust synchronously: anything that does (UIKit
//!   side effects such as showing the keyboard, which posts notifications) is dispatched
//!   async. A nested call that still happens is queued until the running call is done
//!   (calls that answer get a neutral value), never run under the outer `&mut MobileApp`.
//!
//! A panic inside an `extern "C"` function aborts the process (Rust 2024), never unwinds
//! into Swift.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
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

thread_local! {
    /// An `fl_app_*` call is running on this thread (it holds the `&mut MobileApp`).
    static IN_CALL: Cell<bool> = const { Cell::new(false) };
    /// Calls that arrived while another one ran (a Swift callback called back into Rust).
    static DEFERRED: RefCell<VecDeque<Deferred>> = const { RefCell::new(VecDeque::new()) };
}

/// A call held back until the running one is done.
type Deferred = Box<dyn FnOnce(&mut MobileApp)>;

/// Marks the thread as inside a call; clears the mark on every way out.
struct CallGuard;

impl CallGuard {
    fn enter() -> Option<Self> {
        if IN_CALL.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        IN_CALL.set(false);
    }
}

/// Runs `f` on the app. A call that arrives while another `fl_app_*` call runs (a UIKit
/// side effect of a callback, such as a keyboard notification) is queued and runs right
/// after the outer call, still inside it: there is never a second `&mut MobileApp`
/// (review I2). Only the pointer of the outer call is used.
///
/// # Safety
/// `app` is null or a pointer from [`fl_app_new`] not yet freed, used on the main thread.
unsafe fn with_app(app: *mut FlApp, f: impl FnOnce(&mut MobileApp) + 'static) {
    if app.is_null() {
        return;
    }
    let Some(_guard) = CallGuard::enter() else {
        tracing::debug!("a nested fl_app_* call waits for the running one");
        DEFERRED.with_borrow_mut(|q| q.push_back(Box::new(f)));
        return;
    };
    // SAFETY: the caller's contract; the guard makes this the only live reference.
    let app = unsafe { &mut (*app).0 };
    f(app);
    while let Some(next) = DEFERRED.with_borrow_mut(VecDeque::pop_front) {
        next(app);
    }
}

/// Like [`with_app`] for a call that answers. A nested call cannot wait for the running
/// one, so it gets `nested` (logged; Swift never asks this from a callback).
///
/// # Safety
/// As [`with_app`].
unsafe fn query_app<R>(app: *mut FlApp, nested: R, f: impl FnOnce(&mut MobileApp) -> R) -> R {
    if app.is_null() {
        return nested;
    }
    let Some(_guard) = CallGuard::enter() else {
        tracing::warn!("a nested fl_app_* query was refused");
        return nested;
    };
    // SAFETY: the caller's contract; the guard makes this the only live reference.
    let app = unsafe { &mut (*app).0 };
    let r = f(app);
    while let Some(next) = DEFERRED.with_borrow_mut(VecDeque::pop_front) {
        next(app);
    }
    r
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
    if app.is_null() {
        return;
    }
    if IN_CALL.get() {
        // freeing under a running call would leave it a dangling reference
        tracing::error!("fl_app_free inside an fl_app_* call: refused (the app leaks)");
        return;
    }
    DEFERRED.with_borrow_mut(VecDeque::clear);
    // SAFETY: the caller's contract: the box from `fl_app_new`, freed once.
    drop(unsafe { Box::from_raw(app) });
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
    let Some(layer) = (unsafe { Layer::from_raw(layer) }) else {
        return;
    };
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.attach(layer, (width_px, height_px), scale)) };
}

/// The drawable's new size in pixels, and the screen scale.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_resize(app: *mut FlApp, width_px: u32, height_px: u32, scale: f64) {
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.resize((width_px, height_px), scale)) };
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
    unsafe { with_app(app, move |a| a.set_insets(top, right, bottom, left)) };
}

/// The system keyboard's height over the view in points (0 when hidden).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_keyboard_inset(app: *mut FlApp, bottom: f32) {
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.set_keyboard_inset(bottom)) };
}

/// Draws a frame (from the display link). Returns whether another frame is wanted; on
/// `false` Swift pauses the display link until `request_redraw`.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_frame(app: *mut FlApp) -> bool {
    // SAFETY: the caller's contract.
    unsafe { query_app(app, false, MobileApp::frame) }
}

/// One touch: a stable id per finger, its phase (`FL_TOUCH_*`), the position in points.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_touch(app: *mut FlApp, id: u64, phase: u32, x: f32, y: f32) {
    if let Some(phase) = TouchPhase::from_raw(phase) {
        // SAFETY: the caller's contract.
        unsafe { with_app(app, move |a| a.touch(id, phase, x, y)) };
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
    if let Some(t) = unsafe { str_arg(utf8) } {
        let t = t.to_owned();
        // SAFETY: the caller's contract.
        unsafe { with_app(app, move |a| a.text(&t)) };
    }
}

/// A special key of the system keyboard (`FL_KEY_*`).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_key(app: *mut FlApp, key: u32) {
    if let Some(k) = NativeKey::from_raw(key) {
        // SAFETY: the caller's contract.
        unsafe { with_app(app, move |a| a.key(k)) };
    }
}

/// Messages are waiting (the main-thread side of the `wake` callback).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_wake(app: *mut FlApp) {
    // SAFETY: the caller's contract.
    unsafe { with_app(app, MobileApp::wake) };
}

/// The time from [`fl_app_next_wake_ms`] was reached.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_timer(app: *mut FlApp) {
    // SAFETY: the caller's contract.
    unsafe { with_app(app, MobileApp::timer) };
}

/// Milliseconds until `fl_app_timer` is due, `-1` for none. Ask after every call.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_next_wake_ms(app: *mut FlApp) -> i64 {
    // SAFETY: the caller's contract.
    unsafe { query_app(app, None, |a| a.next_wake_in_ms()) }
        .map_or(-1, |ms| i64::try_from(ms).unwrap_or(i64::MAX))
}

/// The scene phase (`FL_PHASE_*`).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_phase(app: *mut FlApp, phase: u32) {
    if let Some(p) = Phase::from_raw(phase) {
        // SAFETY: the caller's contract.
        unsafe { with_app(app, move |a| a.set_phase(p)) };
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
    let Some(u) = (unsafe { str_arg(url) }) else {
        return false;
    };
    // SAFETY: the caller's contract.
    unsafe { query_app(app, false, |a| a.open_url(u).is_some()) }
}

/// A native scanner's result (`FL_SCAN_*`): the QR payload, or RoomPlan's
/// `CapturedStructure` JSON (a `CapturedRoom` is read too). `len` 0: cancelled.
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
    let data = data.to_vec();
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.scanned(kind, &data)) };
}

/// A native scanner failed (`FL_SCAN_*`): `utf8` is the platform's message for the user.
/// A cancelled scan is `fl_app_scanned` with `len` 0 instead.
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread; `utf8` is a
/// NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_scan_failed(app: *mut FlApp, kind: u32, utf8: *const c_char) {
    let kind = match kind {
        0 => ScanKind::PairingQr,
        1 => ScanKind::Room,
        _ => return,
    };
    // SAFETY: the caller's contract.
    let message = unsafe { str_arg(utf8) }.unwrap_or("").to_owned();
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.scan_failed(kind, &message)) };
}

/// Whether the device has a camera (offer the QR scanner).
///
/// # Safety
/// `app` is a live pointer from [`fl_app_new`], on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fl_app_set_can_scan(app: *mut FlApp, can_scan: bool) {
    // SAFETY: the caller's contract.
    unsafe { with_app(app, move |a| a.set_can_scan(can_scan)) };
}

/// The version of the Rust core (static string).
#[unsafe(no_mangle)]
pub extern "C" fn fl_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

    // one test in this module drives the callbacks; its state lives in statics because
    // C callbacks cannot capture
    static APP: AtomicPtr<FlApp> = AtomicPtr::new(std::ptr::null_mut());
    static REENTER: AtomicBool = AtomicBool::new(false);
    static QUEUED_DURING: AtomicUsize = AtomicUsize::new(usize::MAX);

    extern "C" fn redraw(_: *mut c_void) {
        if REENTER.swap(false, Ordering::SeqCst) {
            // what UIKit does when a callback shows the keyboard: a synchronous call back
            // SAFETY: the pointer from fl_app_new, on this (the test's main) thread.
            unsafe { fl_app_set_keyboard_inset(APP.load(Ordering::SeqCst), 300.0) };
            QUEUED_DURING.store(DEFERRED.with_borrow(VecDeque::len), Ordering::SeqCst);
        }
    }

    #[test]
    fn a_nested_call_waits_until_the_running_call_is_done() {
        let dir = std::env::temp_dir().join(format!("fl-ffi-nested-{}", std::process::id()));
        let cfg =
            CString::new(format!(r#"{{"data_dir":"{}","demo":true}}"#, dir.display())).unwrap();
        let callbacks = FlCallbacks {
            ctx: std::ptr::null_mut(),
            request_redraw: Some(redraw),
            wake: None,
            set_keyboard: None,
            save_credentials: None,
            open_url: None,
            copy_text: None,
            request_scan: None,
        };
        // SAFETY: a valid configuration string and callbacks that ignore `ctx`.
        let app = unsafe { fl_app_new(cfg.as_ptr(), callbacks) };
        assert!(!app.is_null());
        APP.store(app, Ordering::SeqCst);
        // SAFETY: the pointer from fl_app_new, on this thread.
        unsafe { fl_app_set_phase(app, 2) };
        REENTER.store(true, Ordering::SeqCst);
        // coming back asks Swift for a frame: the callback calls back into Rust
        // SAFETY: as above.
        unsafe { fl_app_set_phase(app, 0) };
        assert_eq!(
            QUEUED_DURING.load(Ordering::SeqCst),
            1,
            "the nested call was queued, not run under the outer borrow"
        );
        assert!(
            DEFERRED.with_borrow(VecDeque::is_empty),
            "and ran afterwards"
        );
        assert!(!IN_CALL.get());
        // SAFETY: as above; the app is only read here, outside any call.
        assert!((unsafe { &(*app).0 }.keyboard_inset() - 300.0).abs() < 0.01);
        // a query from inside a call gets the neutral answer instead of a second borrow
        let nested = std::rc::Rc::new(Cell::new(0));
        let seen = nested.clone();
        // SAFETY: as above.
        unsafe {
            with_app(app, move |_| {
                // SAFETY: as above.
                seen.set(query_app(app, -1, |_| 7));
            });
        }
        assert_eq!(nested.get(), -1);
        // SAFETY: as above.
        assert_eq!(unsafe { query_app(app, -1, |_| 7) }, 7);
        // SAFETY: as above, freed once.
        unsafe { fl_app_free(app) };
        APP.store(std::ptr::null_mut(), Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
