//! winit window events → the shell (feature `winit`; shared by the native and the web
//! host). egui sees every event first, in the host; `egui_consumed` is its verdict.

use glam::Vec2;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};

use super::host::Host;
use super::shell::{Key, Modifiers, PointerPhase, Shell};
use crate::{PointerButton, PointerEvent};

/// What the host must do after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Nothing,
    /// `RedrawRequested`: draw a frame now.
    Redraw,
    /// The window is closing (unsaved edits were sent to the core host).
    Exit,
}

/// Events after which a surface that failed to recover is worth another try (review I2):
/// the size, scale or visibility may have changed, or the user is interacting.
pub fn resets_surface_retries(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false)
            | WindowEvent::Focused(true)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::KeyboardInput { .. }
    )
}

/// The shell's view of a winit key.
pub fn key(k: &WinitKey) -> Key<'_> {
    match k {
        WinitKey::Character(c) => Key::Char(c.as_str()),
        WinitKey::Named(NamedKey::F3) => Key::F3,
        WinitKey::Named(NamedKey::Escape) => Key::Escape,
        WinitKey::Named(NamedKey::Backspace) => Key::Backspace,
        WinitKey::Named(NamedKey::Enter) => Key::Enter,
        WinitKey::Named(NamedKey::Tab) => Key::Tab,
        _ => Key::Other,
    }
}

pub fn modifiers(m: ModifiersState) -> Modifiers {
    Modifiers {
        ctrl: m.control_key(),
        shift: m.shift_key(),
        alt: m.alt_key(),
        logo: m.super_key(),
    }
}

fn logical(p: PhysicalPosition<f64>, scale: f64) -> Vec2 {
    Vec2::new((p.x / scale) as f32, (p.y / scale) as f32)
}

/// The kiosk's gate (phase 6 review C1): the host calls it for every window event
/// **before** egui sees the event. Any pointer, touch or key input resets the idle
/// timers; `true` means the event woke the screen (or belongs to the waking gesture) and
/// must reach neither egui nor [`window_event`].
pub fn kiosk_gate(
    shell: &mut Shell,
    event: &WindowEvent,
    now_ms: u64,
    host: &mut dyn Host,
) -> bool {
    use crate::app::shell::Activity;
    let a = match event {
        WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed => {
            Activity::Key
        }
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            ..
        } => Activity::Press { touch: false },
        WindowEvent::MouseInput { .. } => Activity::Release,
        WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. } => Activity::Move,
        WindowEvent::Touch(t) => match t.phase {
            TouchPhase::Started => Activity::Press { touch: true },
            TouchPhase::Moved => Activity::Move,
            TouchPhase::Ended | TouchPhase::Cancelled => Activity::Release,
        },
        _ => return false,
    };
    shell.kiosk_activity(a, now_ms, host)
}

/// Routes one window event to the shell.
pub fn window_event(
    shell: &mut Shell,
    event: &WindowEvent,
    egui_consumed: bool,
    now_ms: u64,
    host: &mut dyn Host,
) -> WindowAction {
    if resets_surface_retries(event) {
        shell.reset_surface_retries();
    }
    if let WindowEvent::ModifiersChanged(m) = event {
        shell.set_modifiers(modifiers(m.state()), host);
    }
    if let WindowEvent::KeyboardInput { event: k, .. } = event
        && k.state == ElementState::Pressed
    {
        shell.key(key(&k.logical_key), k.repeat, egui_consumed, now_ms, host);
        return WindowAction::Nothing;
    }
    let scale = shell.scale();
    if kiosk_gate(shell, event, now_ms, host) {
        return WindowAction::Nothing;
    }
    // pointer input goes to egui or the 3D view by where the press happens, not by
    // egui's hover from the last frame (stale with render on demand and on touch, which
    // froze the web client after a tap on a button)
    let phase = match event {
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            ..
        } => Some((PointerPhase::Press, shell.cursor())),
        WindowEvent::MouseInput { .. } => Some((PointerPhase::Release, shell.cursor())),
        WindowEvent::MouseWheel { .. } => Some((PointerPhase::Wheel, shell.cursor())),
        WindowEvent::Touch(t) => Some((
            match t.phase {
                TouchPhase::Started => PointerPhase::Press,
                TouchPhase::Moved => PointerPhase::Move,
                TouchPhase::Ended | TouchPhase::Cancelled => PointerPhase::Release,
            },
            logical(t.location, scale),
        )),
        _ => None,
    };
    if let Some((phase, pos)) = phase
        && shell.pointer_to_egui(phase, pos)
    {
        return WindowAction::Nothing;
    }
    match event {
        WindowEvent::CloseRequested => {
            // a dirty settings form asks first; the host polls `Shell::take_quit` (P10.5.1)
            return if shell.close_requested() {
                WindowAction::Exit
            } else {
                WindowAction::Nothing
            };
        }
        WindowEvent::Resized(size) => shell.resize((size.width, size.height), host),
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => shell.set_scale(*scale_factor),
        WindowEvent::Occluded(false) => shell.exposed(host),
        WindowEvent::RedrawRequested => return WindowAction::Redraw,
        WindowEvent::CursorMoved { position, .. } => {
            shell.cursor_moved(logical(*position, scale), now_ms, host);
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                MouseButton::Left => PointerButton::Primary,
                MouseButton::Right => PointerButton::Secondary,
                MouseButton::Middle => PointerButton::Middle,
                _ => return WindowAction::Nothing,
            };
            let pos = shell.cursor();
            let ev = match state {
                ElementState::Pressed => PointerEvent::Down { id: 0, pos, button },
                ElementState::Released => PointerEvent::Up { id: 0, pos },
            };
            shell.pointer(ev, now_ms, host);
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let delta = match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                // trackpads: ~ 50 logical px per wheel step
                MouseScrollDelta::PixelDelta(p) => (p.y / scale) as f32 / 50.0,
            };
            if delta != 0.0 {
                let pos = shell.cursor();
                shell.pointer(PointerEvent::Wheel { delta, pos }, now_ms, host);
            }
        }
        WindowEvent::Touch(t) => {
            // touch ids are offset so they never collide with the mouse pointer (0)
            let id = t.id + 1;
            let pos = logical(t.location, scale);
            let ev = match t.phase {
                TouchPhase::Started => PointerEvent::Down {
                    id,
                    pos,
                    button: PointerButton::Touch,
                },
                TouchPhase::Moved => PointerEvent::Move { id, pos },
                TouchPhase::Ended => PointerEvent::Up { id, pos },
                TouchPhase::Cancelled => PointerEvent::Cancel { id },
            };
            shell.pointer(ev, now_ms, host);
        }
        _ => {}
    }
    WindowAction::Nothing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_events_reset_surface_retries() {
        assert!(resets_surface_retries(&WindowEvent::Occluded(false)));
        assert!(resets_surface_retries(&WindowEvent::Resized(
            winit::dpi::PhysicalSize::new(800, 600)
        )));
        assert!(resets_surface_retries(&WindowEvent::Focused(true)));
        assert!(!resets_surface_retries(&WindowEvent::RedrawRequested));
        assert!(!resets_surface_retries(&WindowEvent::Occluded(true)));
    }

    #[test]
    fn keys_map_to_the_shell() {
        assert_eq!(key(&WinitKey::Named(NamedKey::F3)), Key::F3);
        assert_eq!(key(&WinitKey::Character("e".into())), Key::Char("e"));
        assert_eq!(key(&WinitKey::Named(NamedKey::ArrowUp)), Key::Other);
    }
}
