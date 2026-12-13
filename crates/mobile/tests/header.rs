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

/// A Rust FFI type as the header spells it.
fn c_type(rust: &str) -> String {
    match rust.trim() {
        "*mut FlApp" => "FlApp *",
        "*const c_char" => "const char *",
        "*mut c_void" => "void *",
        "*const u8" => "const uint8_t *",
        "u32" => "uint32_t",
        "u64" => "uint64_t",
        "i64" => "int64_t",
        "usize" => "size_t",
        "f32" => "float",
        "f64" => "double",
        "bool" => "bool",
        "FlCallbacks" => "FlCallbacks",
        "" => "void",
        other => panic!("no C spelling for {other}"),
    }
    .to_owned()
}

/// `name -> (return type, parameter types)` from `ffi.rs` (signatures joined over lines).
fn rust_signatures() -> Vec<(String, String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = FFI;
    while let Some(i) = rest.find("extern \"C\" fn ") {
        let sig_start = i + "extern \"C\" fn ".len();
        let end = rest[sig_start..].find('{').map(|e| sig_start + e).unwrap();
        let exported = rest[..i].ends_with("pub ") || rest[..i].ends_with("pub unsafe ");
        let sig: String = rest[sig_start..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        rest = &rest[end..];
        if !exported {
            continue; // a test's callback
        }
        let Some((name, after)) = sig.split_once('(') else {
            continue;
        };
        let (params, ret) = after.rsplit_once(')').unwrap();
        let ret = ret.trim().strip_prefix("->").unwrap_or("").trim();
        let params: Vec<String> = params
            .split(',')
            .filter(|p| !p.trim().is_empty())
            .map(|p| c_type(p.split_once(':').unwrap().1))
            .collect();
        out.push((name.trim().to_owned(), c_type(ret), params));
    }
    out.sort();
    out
}

/// The same from the header's declarations.
fn c_signatures() -> Vec<(String, String, Vec<String>)> {
    let decls: String = HEADER
        .lines()
        .filter(|l| !l.trim_start().starts_with("//") && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = Vec::new();
    for d in decls.split(';') {
        let d = d.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(i) = d.find("fl_") else { continue };
        if d.contains("(*") || !d[i..].contains('(') {
            continue;
        }
        let (head, params) = d.split_once('(').unwrap();
        let name = head[i..]
            .rsplit(' ')
            .next()
            .unwrap()
            .trim_start_matches('*')
            .to_owned();
        let ret = head[..head.len() - name.len()]
            .rsplit('}')
            .next()
            .unwrap()
            .trim()
            .to_owned();
        let ret = if ret.ends_with('*') {
            format!("{} *", ret.trim_end_matches('*').trim())
        } else {
            ret
        };
        let params: Vec<String> = params
            .trim_end_matches(')')
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != "void")
            .map(|p| {
                // drop the parameter name: the last identifier
                let (ty, _) = p.rsplit_once([' ', '*']).unwrap();
                let star = p[ty.len()..].starts_with('*');
                let ty = ty.trim();
                if star || ty.ends_with('*') {
                    format!("{} *", ty.trim_end_matches('*').trim())
                } else {
                    ty.to_owned()
                }
            })
            .collect();
        out.push((name, ret, params));
    }
    out.sort();
    out
}

/// Review phase-13 M4: parameter types, their order and the return types match, not
/// only the names.
#[test]
fn header_signatures_match_the_exports() {
    let r = rust_signatures();
    assert!(r.len() >= 15, "{r:?}");
    assert_eq!(r, c_signatures());
}

/// Review phase-13 M4: a reordered callback field would call the wrong Swift function.
#[test]
fn callback_fields_are_in_the_same_order() {
    let rust_struct = &FFI[FFI.find("pub struct FlCallbacks {").unwrap()..];
    let rust_struct = &rust_struct[..rust_struct.find('}').unwrap()];
    let rust: Vec<&str> = rust_struct
        .lines()
        .filter_map(|l| l.trim().strip_prefix("pub ")?.split(':').next())
        .filter(|n| !n.starts_with("struct"))
        .collect();
    let c_struct = &HEADER[HEADER.find("typedef struct FlCallbacks {").unwrap()..];
    let c_struct = &c_struct[..c_struct.find("} FlCallbacks;").unwrap()];
    let c: Vec<&str> = c_struct
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//") && l.ends_with(';'))
        .map(|l| match l.find("(*") {
            Some(i) => l[i + 2..].split(')').next().unwrap(),
            None => l.trim_end_matches(';').rsplit(['*', ' ']).next().unwrap(),
        })
        .collect();
    assert_eq!(rust.len(), 8, "{rust:?}");
    assert_eq!(rust, c);
}
