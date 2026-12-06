//! The macOS unified title bar (P8.12.2, D38, design U32): a transparent, full-size title
//! bar whose window buttons ("traffic lights") sit at the top of the rail, centred on the
//! 56-px header row. The empty header drags the window; a double-click zooms it.
//!
//! winit sets the window up ([`attributes`]); AppKit is only used to move the three
//! buttons ([`TitleBar::layout`]). The platform-independent parts (the insets the UI
//! leaves free, the double-click) are here too so they are tested on every OS.

use floorlight_ui::app::host::ChromeInsets;

/// The header row the buttons are centred on (logical px, `Header::HEIGHT_DESKTOP`).
pub const ROW_H: f64 = 56.0;
/// The close button's left edge (logical px from the window's left edge).
pub const FIRST_X: f64 = 20.0;
/// From one button's left edge to the next (the macOS spacing).
pub const STEP_X: f64 = 20.0;
/// The width of the title-bar container we keep: the buttons and a margin. Everything right
/// of it gets its mouse-downs in the content view (egui), not in AppKit's title bar.
pub const CONTAINER_W: f64 = 90.0;

/// Two presses at most this far apart (ms, px) are a double-click.
const DOUBLE_CLICK_MS: u64 = 500;
const DOUBLE_CLICK_PX: f32 = 5.0;

/// What the shell leaves free for the window buttons. `lights` is where the buttons sit
/// (logical px); `None` on every other OS, in fullscreen (macOS hides them) and in the kiosk.
pub fn insets(
    macos: bool,
    kiosk: bool,
    fullscreen: bool,
    lights: Option<egui::Rect>,
) -> ChromeInsets {
    ChromeInsets {
        traffic_lights: if macos && !kiosk && !fullscreen {
            lights
        } else {
            None
        },
    }
}

/// The rect of three buttons of `size` (logical px) laid out by [`TitleBar::layout`].
pub fn lights_rect(size: (f64, f64)) -> egui::Rect {
    let (w, h) = size;
    let top = (ROW_H - h) / 2.0;
    egui::Rect::from_min_max(
        egui::pos2(FIRST_X as f32, top as f32),
        egui::pos2((FIRST_X + 2.0 * STEP_X + w) as f32, (top + h) as f32),
    )
}

/// Detects a double-click on the drag area.
#[derive(Debug, Default)]
pub struct DoubleClick {
    last: Option<(u64, egui::Pos2)>,
}

impl DoubleClick {
    /// A press at `now_ms`, `at`; `true` when it completes a double-click (then the next
    /// press starts over).
    pub fn press(&mut self, now_ms: u64, at: egui::Pos2) -> bool {
        let double = self.last.is_some_and(|(t, p)| {
            now_ms.saturating_sub(t) <= DOUBLE_CLICK_MS && p.distance(at) <= DOUBLE_CLICK_PX
        });
        self.last = if double { None } else { Some((now_ms, at)) };
        double
    }
}

/// `true` when the app runs as a bare binary rather than from `<name>.app/Contents/MacOS/`.
/// Only a bundle has an icon macOS shows in the Dock; a bare binary gets the generic
/// "exec" icon unless the app sets one ([`set_dock_icon`]).
pub fn needs_dock_icon(exe: &std::path::Path) -> bool {
    let mut parts = exe.components().rev().skip(1).map(|c| c.as_os_str());
    let in_bundle = parts.next().is_some_and(|c| c == "MacOS")
        && parts.next().is_some_and(|c| c == "Contents")
        && parts
            .next()
            .and_then(|c| c.to_str())
            .is_some_and(|c| c.ends_with(".app"));
    !in_bundle
}

/// The bundle's icon (Apple's icon grid, built by `cargo xtask brand`).
#[cfg(target_os = "macos")]
const ICNS: &[u8] = include_bytes!("../../../assets/brand/floorlight.icns");

/// Sets the Dock icon when the app runs as a bare binary (see [`needs_dock_icon`]).
/// Must run on the main thread (winit's event loop); does nothing elsewhere.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn set_dock_icon() {
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{MainThreadMarker, NSData};

    let bare = std::env::current_exe().is_ok_and(|exe| needs_dock_icon(&exe));
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if !bare {
        return;
    }
    let data = NSData::with_bytes(ICNS);
    let Some(image) = NSImage::initWithData(mtm.alloc::<NSImage>(), &data) else {
        tracing::warn!("cannot decode the Dock icon");
        return;
    };
    // SAFETY: a plain AppKit setter on the main thread (checked by `MainThreadMarker`).
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
}

/// The window attributes of the unified title bar.
#[cfg(target_os = "macos")]
pub fn attributes(attrs: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attrs
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_title_hidden(true)
        .with_movable_by_window_background(false)
}

/// Moves the window buttons into the rail head.
#[cfg(target_os = "macos")]
pub struct TitleBar;

// AppKit's view getters and frame setters are `unsafe` in objc2-app-kit 0.2; this is the
// only unsafe code in the workspace (ADR 0031 addendum 21), kept to these two functions.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
impl TitleBar {
    /// Lays the buttons out again (after creation and after every resize, focus change
    /// or fullscreen exit: AppKit puts them back on its own layout passes). Returns the
    /// buttons' rect, or `None` when the window has no buttons (fullscreen, kiosk).
    pub fn layout(window: &winit::window::Window) -> Option<egui::Rect> {
        use objc2_app_kit::{NSView, NSWindowButton};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(h) = handle.as_raw() else {
            return None;
        };
        // SAFETY: winit hands out a valid NSView pointer for the window's lifetime, and this
        // runs on the main thread (winit's event loop).
        let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
        let ns_window = view.window()?;
        let buttons = [
            NSWindowButton::NSWindowCloseButton,
            NSWindowButton::NSWindowMiniaturizeButton,
            NSWindowButton::NSWindowZoomButton,
        ]
        .map(|b| ns_window.standardWindowButton(b));
        let [Some(close), Some(mini), Some(zoom)] = buttons else {
            return None;
        };
        // the buttons' superview (NSTitlebarView) sits in NSTitlebarContainerView, which
        // sits in the window's frame view
        // SAFETY: plain AppKit view-hierarchy getters and frame setters on the main thread.
        unsafe {
            let bar = close.superview()?;
            let container = bar.superview()?;
            let frame_view = container.superview()?;
            let outer = frame_view.bounds();
            let mut c = container.frame();
            c.size.height = ROW_H;
            c.size.width = CONTAINER_W;
            c.origin.x = 0.0;
            c.origin.y = if frame_view.isFlipped() {
                0.0
            } else {
                outer.size.height - ROW_H
            };
            container.setFrame(c);
            let mut b = bar.frame();
            b.origin.x = 0.0;
            b.origin.y = 0.0;
            b.size = c.size;
            bar.setFrame(b);
            let size = close.frame().size;
            for (i, btn) in [&close, &mini, &zoom].into_iter().enumerate() {
                let mut o = btn.frame().origin;
                o.x = FIRST_X + STEP_X * i as f64;
                o.y = (ROW_H - size.height) / 2.0;
                btn.setFrameOrigin(o);
            }
            if std::env::var_os("FLOORLIGHT_TITLEBAR_PROBE").is_some() {
                probe(&frame_view, outer.size.height, view);
            }
            Some(lights_rect((size.width, size.height)))
        }
    }
}

/// Spike (D38): which view gets a mouse-down at points along the header. Logged once per
/// layout with `FLOORLIGHT_TITLEBAR_PROBE=1`.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn probe(frame_view: &objc2_app_kit::NSView, height: f64, content: &objc2_app_kit::NSView) {
    for (x, y) in [
        (30.0, 28.0),
        (100.0, 28.0),
        (300.0, 28.0),
        (700.0, 10.0),
        (700.0, 28.0),
        (1000.0, 28.0),
    ] {
        // NSPoint without naming objc2-foundation: reuse a frame's origin
        let mut pt = frame_view.frame().origin;
        pt.x = x;
        pt.y = if frame_view.isFlipped() {
            y
        } else {
            height - y
        };
        // SAFETY: a hit test on the main thread
        let hit = unsafe { frame_view.hitTest(pt) };
        let ours = hit
            .as_deref()
            .is_some_and(|v| std::ptr::eq(v, content) || unsafe { v.isDescendantOf(content) });
        let class = hit.as_deref().map(|v| v.class().name().to_owned());
        tracing::info!(x, y, ours, ?class, "title bar hit test");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bare binary (`cargo run`, `target/release/floorlight`) has no bundle icon, so the
    /// app sets the Dock icon itself; inside `floorlight.app` the bundle's icon is used.
    #[test]
    fn dock_icon_only_outside_a_bundle() {
        use std::path::Path;
        assert!(needs_dock_icon(Path::new(
            "/Users/me/floorlight/target/release/floorlight"
        )));
        assert!(!needs_dock_icon(Path::new(
            "/Applications/floorlight.app/Contents/MacOS/floorlight"
        )));
        assert!(!needs_dock_icon(Path::new(
            "/Users/me/Apps/Floorlight Beta.app/Contents/MacOS/floorlight"
        )));
    }

    /// P8.12.2: no insets on Linux or Windows, in the kiosk and in fullscreen.
    #[test]
    fn no_inset_off_macos() {
        let l = Some(lights_rect((14.0, 16.0)));
        assert_eq!(insets(false, false, false, l), ChromeInsets::default());
        assert_eq!(insets(true, true, false, l), ChromeInsets::default());
        assert_eq!(insets(true, false, true, l), ChromeInsets::default());
        assert_eq!(insets(true, false, false, l).traffic_lights, l);
    }

    /// The buttons are centred on the 56-px header row and start at x = 20 (D38).
    #[test]
    fn lights_are_centred_on_the_header_row() {
        let r = lights_rect((14.0, 16.0));
        assert_eq!(r.center().y, 28.0);
        assert_eq!(r.min.x, 20.0);
        assert_eq!(r.max.x, 74.0);
        assert!(r.max.x < CONTAINER_W as f32);
    }

    #[test]
    fn double_click_needs_two_close_presses() {
        let mut d = DoubleClick::default();
        let p = egui::pos2(300.0, 20.0);
        assert!(!d.press(1_000, p));
        assert!(d.press(1_300, p + egui::vec2(2.0, 0.0)));
        // a third press starts over
        assert!(!d.press(1_400, p));
        // too slow
        assert!(!d.press(2_000, p));
        // too far
        assert!(!d.press(2_100, p + egui::vec2(40.0, 0.0)));
    }
}
