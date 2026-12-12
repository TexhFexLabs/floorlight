//! Text from the native keyboard (ADR 0071). On iOS the Swift host shows the system
//! keyboard through a hidden `UIKeyInput` view while egui has a text field focused (the
//! default; the built-in on-screen keyboard stays available in the settings). Typed text
//! and the few special keys arrive here and become egui events.

/// A special key from the native keyboard (the C ABI's `uint32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeKey {
    Backspace,
    Enter,
    Tab,
    Escape,
}

impl NativeKey {
    /// `0` backspace, `1` enter, `2` tab, `3` escape (`FL_KEY_*` in the header).
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Backspace),
            1 => Some(Self::Enter),
            2 => Some(Self::Tab),
            3 => Some(Self::Escape),
            _ => None,
        }
    }

    fn egui(self) -> egui::Key {
        match self {
            Self::Backspace => egui::Key::Backspace,
            Self::Enter => egui::Key::Enter,
            Self::Tab => egui::Key::Tab,
            Self::Escape => egui::Key::Escape,
        }
    }
}

/// Appends a press and a release of `key`.
pub fn key_events(key: NativeKey, out: &mut Vec<egui::Event>) {
    for pressed in [true, false] {
        out.push(egui::Event::Key {
            key: key.egui(),
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

/// Appends typed text. A newline from the keyboard's return key is an Enter press, not
/// text (single-line fields would ignore it otherwise); control characters are dropped.
pub fn text_events(text: &str, out: &mut Vec<egui::Event>) {
    let mut run = String::new();
    for c in text.chars() {
        if c == '\n' || c == '\r' {
            if !run.is_empty() {
                out.push(egui::Event::Text(std::mem::take(&mut run)));
            }
            key_events(NativeKey::Enter, out);
        } else if !c.is_control() {
            run.push(c);
        }
    }
    if !run.is_empty() {
        out.push(egui::Event::Text(run));
    }
}

/// The native keyboard's state after a frame (the C ABI's `uint32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardMode {
    Hidden = 0,
    Text = 1,
    /// A secure field (no suggestions, no recording).
    Password = 2,
}

/// The keyboard for this frame: egui asks for text input (`ime`) and the user did not
/// pick the built-in on-screen keyboard.
pub fn keyboard_mode(
    output: &egui::PlatformOutput,
    osk: floorlight_ui::app::settings::OskMode,
) -> KeyboardMode {
    use floorlight_ui::app::settings::OskMode;
    match &output.ime {
        Some(ime) if osk == OskMode::Never => match ime.purpose {
            egui::IMEPurpose::Password => KeyboardMode::Password,
            egui::IMEPurpose::Normal | egui::IMEPurpose::Terminal => KeyboardMode::Text,
        },
        _ => KeyboardMode::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_ui::app::settings::OskMode;

    #[test]
    fn keys_decode_and_press_then_release() {
        assert_eq!(NativeKey::from_raw(1), Some(NativeKey::Enter));
        assert_eq!(NativeKey::from_raw(9), None);
        let mut out = Vec::new();
        key_events(NativeKey::Backspace, &mut out);
        assert!(matches!(
            out.as_slice(),
            [
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    ..
                },
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: false,
                    ..
                }
            ]
        ));
    }

    #[test]
    fn newlines_become_enter_and_control_characters_vanish() {
        let mut out = Vec::new();
        text_events("ab\u{7}c\nd", &mut out);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], egui::Event::Text("abc".into()));
        assert!(matches!(
            out[1],
            egui::Event::Key {
                key: egui::Key::Enter,
                pressed: true,
                ..
            }
        ));
        assert_eq!(out[3], egui::Event::Text("d".into()));
    }

    #[test]
    fn native_keyboard_follows_ime_unless_the_builtin_one_is_chosen() {
        let mut o = egui::PlatformOutput::default();
        assert_eq!(keyboard_mode(&o, OskMode::Never), KeyboardMode::Hidden);
        o.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Normal,
            rect: egui::Rect::ZERO,
            cursor_rect: egui::Rect::ZERO,
            should_interrupt_composition: false,
        });
        assert_eq!(keyboard_mode(&o, OskMode::Never), KeyboardMode::Text);
        assert_eq!(keyboard_mode(&o, OskMode::Auto), KeyboardMode::Hidden);
        assert_eq!(keyboard_mode(&o, OskMode::Always), KeyboardMode::Hidden);
        if let Some(ime) = &mut o.ime {
            ime.purpose = egui::IMEPurpose::Password;
        }
        assert_eq!(keyboard_mode(&o, OskMode::Never), KeyboardMode::Password);
    }
}
