//! The C header the Swift app imports (`ios/Floorlight/Bridge/floorlight.h`) declares
//! exactly the functions `ffi.rs` exports, and its constants match the Rust enums.

use floorlight_mobile::keys::{KeyboardMode, NativeKey};
use floorlight_mobile::lifecycle::Phase;
use floorlight_mobile::platform::ScanKind;
use floorlight_mobile::touch::TouchPhase;

const HEADER: &str = include_str!("../../../ios/Floorlight/Bridge/floorlight.h");
const FFI: &str = include_str!("../src/ffi.rs");

fn exported() -> Vec<String> {
    let mut v: Vec<String> = FFI
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = l
                .strip_prefix("pub unsafe extern \"C\" fn ")
                .or_else(|| l.strip_prefix("pub extern \"C\" fn "))?;
            Some(rest.split('(').next()?.to_owned())
        })
        .collect();
    v.sort();
    v
}

fn declared() -> Vec<String> {
    let mut v: Vec<String> = HEADER
        .lines()
        .filter(|l| !l.trim_start().starts_with("//") && !l.contains("(*"))
        .filter_map(|l| {
            let i = l.find("fl_")?;
            let name: String = l[i..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            l[i + name.len()..].starts_with('(').then_some(name)
        })
        .collect();
    v.sort();
    v
}

fn define(name: &str) -> u32 {
    HEADER
        .lines()
        .find_map(|l| l.strip_prefix(&format!("#define {name} ")))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_else(|| panic!("#define {name} missing"))
}

#[test]
fn header_declares_every_export_and_nothing_else() {
    let e = exported();
    assert!(e.len() >= 15, "the parser found the exports: {e:?}");
    assert_eq!(e, declared());
}

#[test]
fn header_constants_match_the_rust_enums() {
    for (n, v) in [
        ("FL_TOUCH_BEGAN", TouchPhase::Began),
        ("FL_TOUCH_MOVED", TouchPhase::Moved),
        ("FL_TOUCH_ENDED", TouchPhase::Ended),
        ("FL_TOUCH_CANCELLED", TouchPhase::Cancelled),
    ] {
        assert_eq!(TouchPhase::from_raw(define(n)), Some(v), "{n}");
    }
    for (n, v) in [
        ("FL_KEY_BACKSPACE", NativeKey::Backspace),
        ("FL_KEY_ENTER", NativeKey::Enter),
        ("FL_KEY_TAB", NativeKey::Tab),
        ("FL_KEY_ESCAPE", NativeKey::Escape),
    ] {
        assert_eq!(NativeKey::from_raw(define(n)), Some(v), "{n}");
    }
    for (n, v) in [
        ("FL_PHASE_ACTIVE", Phase::Active),
        ("FL_PHASE_INACTIVE", Phase::Inactive),
        ("FL_PHASE_BACKGROUND", Phase::Background),
    ] {
        assert_eq!(Phase::from_raw(define(n)), Some(v), "{n}");
    }
    assert_eq!(define("FL_KEYBOARD_HIDDEN"), KeyboardMode::Hidden as u32);
    assert_eq!(define("FL_KEYBOARD_TEXT"), KeyboardMode::Text as u32);
    assert_eq!(
        define("FL_KEYBOARD_PASSWORD"),
        KeyboardMode::Password as u32
    );
    assert_eq!(define("FL_SCAN_PAIRING_QR"), ScanKind::PairingQr as u32);
    assert_eq!(define("FL_SCAN_ROOM"), ScanKind::Room as u32);
}
