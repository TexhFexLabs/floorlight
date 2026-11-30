//! Every character the UI draws must exist in the vendored Geist fonts (owner report
//! 2026-11-30: the media card's play symbol showed as an empty box; P8.1.3), and the only
//! non-ASCII characters are typographic ones: icons are vector paths (ADR 0040). Scans the
//! string literals in `crates/ui/src` and the Fluent files.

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

/// Every non-ASCII character in the UI strings and the Fluent files.
fn ui_chars() -> BTreeSet<char> {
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
    chars.retain(|c| !c.is_whitespace());
    chars
}

/// The typographic characters Geist covers that UI text may use (design spec §4.3).
const ALLOWED: &str = "·–—…°²₂→←äöüÄÖÜß€×„“”‚‘’−•";

/// Symbol glyphs still used as icons until P8.1.4 replaces them with vector icons.
/// P8.1.4 empties this list.
const PENDING_ICONS: &str = "↩⏭⏮⏵⏶⏷⏸▶◀○☰⚙⚠⚫⛓✏✖➡⬅⬆🏠🗑";

#[test]
fn every_drawn_character_has_a_glyph() {
    let ctx = egui::Context::default();
    floorlight_ui::ds::text::install_fonts(&ctx, false);
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let font = egui::FontId::proportional(14.0);
    let missing: Vec<char> = ctx.fonts_mut(|f| {
        ui_chars()
            .into_iter()
            .filter(|&c| !PENDING_ICONS.contains(c) && !f.has_glyph(&font, c))
            .collect()
    });
    assert!(
        missing.is_empty(),
        "no glyph in Geist for: {}",
        missing
            .iter()
            .map(|c| format!("{c} (U+{:04X})", *c as u32))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

#[test]
fn ui_strings_use_only_covered_typographic_glyphs() {
    let bad: Vec<char> = ui_chars()
        .into_iter()
        .filter(|&c| !ALLOWED.contains(c) && !PENDING_ICONS.contains(c))
        .collect();
    assert!(
        bad.is_empty(),
        "symbols in UI strings (use ds::icon): {bad:?}"
    );
}
