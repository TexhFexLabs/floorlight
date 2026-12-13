//! Embeds the browser client from `dist/` (feature `web-assets`, P3.3.3).
//!
//! `cargo xtask web-build` fills `dist/`. Without the feature the table is empty. With
//! the feature but without `dist/`, the build warns and embeds nothing (so
//! `--all-features` checks work everywhere); release builds set
//! `FLOORLIGHT_REQUIRE_WEB=1` to turn that into an error.

use std::fmt::Write;
use std::path::{Path, PathBuf};

/// Files larger than this with a `.gz` sibling are embedded compressed only.
const GZ_ONLY_OVER: u64 = 256 * 1024;

fn files(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, base, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            out.push(rel.to_path_buf());
        }
    }
}

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let dist = manifest.join("../../dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    println!("cargo:rerun-if-env-changed=FLOORLIGHT_REQUIRE_WEB");
    let wanted = std::env::var_os("CARGO_FEATURE_WEB_ASSETS").is_some();
    let required = std::env::var("FLOORLIGHT_REQUIRE_WEB").is_ok_and(|v| v == "1");
    let mut table = String::from("pub static ASSETS: &[Asset] = &[\n");
    if wanted {
        let mut list = Vec::new();
        files(&dist, &dist, &mut list);
        list.sort();
        let has_index = list.iter().any(|p| p == Path::new("index.html"));
        if !has_index {
            let msg = format!(
                "{} has no web client; run `cargo xtask web-build` first",
                dist.display()
            );
            if required {
                panic!("{msg}");
            }
            println!("cargo:warning={msg}");
        }
        for rel in &list {
            let name = rel.to_string_lossy().replace('\\', "/");
            if name.ends_with(".gz") || name == "size.json" {
                continue;
            }
            let abs = dist.join(rel).canonicalize().expect("listed files exist");
            let gz = dist.join(format!("{}.gz", rel.display()));
            let gz = if gz.exists() {
                format!(
                    "Some(include_bytes!({:?}))",
                    gz.canonicalize().expect("exists").display().to_string()
                )
            } else {
                "None".into()
            };
            // a large file with a gzip sibling is embedded once, compressed: the hub
            // inflates it for the rare client without gzip (binary budget, SPEC §7)
            let big = std::fs::metadata(&abs).map_or(0, |m| m.len()) > GZ_ONLY_OVER;
            let raw = if big && gz != "None" {
                "&[]".to_owned()
            } else {
                format!("include_bytes!({:?})", abs.display().to_string())
            };
            let _ = writeln!(
                table,
                "    Asset {{ path: {name:?}, raw: {raw}, gz: {gz} }},"
            );
        }
    }
    table.push_str("];\n");
    std::fs::write(out.join("web_assets.rs"), table).expect("OUT_DIR is writable");
}
