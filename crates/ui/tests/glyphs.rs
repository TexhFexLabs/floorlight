//! Every character the UI draws must exist in the fonts egui ships with (owner report
//! 2026-11-30: the media card's ▶ showed as an empty box). Scans the string literals in
//! `crates/ui/src` and the Fluent files.

use std::collections::BTreeSet;
use std::path::Path;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Non-ASCII characters inside `"…"` literals, outside comments and test modules.
fn literal_chars(text: &str, out: &mut BTreeSet<char>) {
    for line in text.lines() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            break;
        }
        let code = line.split("//").next().unwrap_or("");
        let mut inside = false;
        for c in code.chars() {
            if c == '"' {
                inside = !inside;
            } else if inside && !c.is_ascii() {
                out.insert(c);
            }
        }
    }
}

#[test]
fn every_drawn_character_has_a_glyph() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut chars = BTreeSet::new();
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    for f in files {
        literal_chars(&std::fs::read_to_string(f).unwrap(), &mut chars);
    }
    for lang in ["en", "de"] {
        let ftl = std::fs::read_to_string(root.join(format!("i18n/{lang}/main.ftl"))).unwrap();
        chars.extend(
            ftl.lines()
                .filter(|l| !l.starts_with('#'))
                .flat_map(str::chars)
                .filter(|c| !c.is_ascii()),
        );
    }
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let font = egui::FontId::proportional(14.0);
    let missing: Vec<char> = ctx.fonts_mut(|f| {
        chars
            .iter()
            .copied()
            .filter(|&c| !c.is_whitespace() && !f.has_glyph(&font, c))
            .collect()
    });
    assert!(
        missing.is_empty(),
        "no glyph in egui's fonts for: {}",
        missing
            .iter()
            .map(|c| format!("{c} (U+{:04X})", *c as u32))
            .collect::<Vec<_>>()
            .join(", ")
    );
}
