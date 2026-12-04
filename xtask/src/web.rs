//! The browser client's build (P3.3.1, P3.3.3).
//!
//! `cargo xtask web-build [--dev]`:
//! 1. builds `floorlight-web` for `wasm32-unknown-unknown` (profile `web`: release with
//!    `opt-level = "z"` and full LTO; `--dev`: the debug profile);
//! 2. runs `wasm-bindgen --target web` (the CLI must match the crate version exactly);
//! 3. runs `wasm-opt -Oz` (binaryen; not with `--dev`);
//! 4. puts a content hash into the JS and wasm file names (they are cached forever);
//! 5. copies `index.html` (with the hashed script name), the manifest, the service worker
//!    and the icons;
//! 6. writes a `.gz` sibling for every file (level 9) and `dist/size.json`.
//!
//! `cargo xtask web-size-check` fails if the first load is above [`FIRST_LOAD_BUDGET`].

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The `wasm-bindgen` crate version in `Cargo.lock`; the CLI must match it exactly.
pub const WASM_BINDGEN_VERSION: &str = "0.2.130";

/// The first load (html + js + wasm + manifest), gzip-compressed (P3.3.3).
pub const FIRST_LOAD_BUDGET: u64 = 5 * 1024 * 1024;

/// wasm features rustc emits for `wasm32-unknown-unknown` by default; wasm-opt must
/// accept them, and must not add others (Safari and older Chromium).
const WASM_OPT_FEATURES: &[&str] = &[
    "--enable-bulk-memory",
    "--enable-mutable-globals",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-reference-types",
    "--enable-multivalue",
];

fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("cannot run {:?}: {e}", cmd.get_program()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{:?} failed with {status}", cmd.get_program()))
    }
}

/// Checks that the installed `wasm-bindgen` CLI has exactly the crate's version.
pub fn check_bindgen_version(output: &str) -> Result<(), String> {
    let got = output.split_whitespace().nth(1).unwrap_or("");
    if got == WASM_BINDGEN_VERSION {
        Ok(())
    } else {
        Err(format!(
            "wasm-bindgen CLI {got:?} does not match the crate ({WASM_BINDGEN_VERSION}); \
             install it with `cargo install wasm-bindgen-cli --version {WASM_BINDGEN_VERSION} --locked`"
        ))
    }
}

/// FNV-1a, 64 bit: a stable content hash for cache-busting file names.
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The service worker with its cache named after the build (`{{BUILD}}`), so a new
/// release gets a new worker that deletes the older builds' caches (review M12).
pub fn stamp_service_worker(sw: &str, build: &str) -> Result<String, String> {
    if !sw.contains("{{BUILD}}") {
        return Err("sw.js no longer has the {{BUILD}} placeholder".into());
    }
    Ok(sw.replace("{{BUILD}}", build))
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn write(p: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(p, bytes).map_err(|e| format!("{}: {e}", p.display()))
}

fn gzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(bytes).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

pub fn web_build(root: &Path, args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut dev = false;
    let mut demo = false;
    for a in args {
        match a.as_str() {
            "--dev" => dev = true,
            "--demo" => demo = true,
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let out = Command::new("wasm-bindgen")
        .arg("--version")
        .output()
        .map_err(|_| {
            format!(
                "wasm-bindgen is not installed; run `cargo install wasm-bindgen-cli --version {WASM_BINDGEN_VERSION} --locked`"
            )
        })?;
    check_bindgen_version(&String::from_utf8_lossy(&out.stdout))?;
    if !dev && Command::new("wasm-opt").arg("--version").output().is_err() {
        return Err(
            "wasm-opt is not installed; install binaryen (`brew install binaryen`, \
             `apt install binaryen`) or build with --dev"
                .into(),
        );
    }

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut build = Command::new(cargo);
    build.current_dir(root).args([
        "build",
        "-p",
        "floorlight-web",
        "--target",
        "wasm32-unknown-unknown",
    ]);
    if demo {
        build.args(["--features", "demo-site"]);
    }
    let profile = if dev {
        "debug"
    } else {
        build.args(["--profile", "web"]);
        "web"
    };
    run(&mut build)?;
    let wasm = root
        .join("target/wasm32-unknown-unknown")
        .join(profile)
        .join("floorlight_web.wasm");
    let tmp = root.join(if demo {
        "target/web-bindgen-demo"
    } else {
        "target/web-bindgen"
    });
    let _ = std::fs::remove_dir_all(&tmp);
    run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(&tmp)
        .arg(&wasm))?;
    let bg = tmp.join("floorlight_web_bg.wasm");
    if !dev {
        run(Command::new("wasm-opt")
            .args(["-Oz", "--strip-debug", "--strip-producers"])
            .args(WASM_OPT_FEATURES)
            .arg(&bg)
            .arg("-o")
            .arg(&bg))?;
    }

    let dist = root.join(if demo { "dist-demo" } else { "dist" });
    let _ = std::fs::remove_dir_all(&dist);
    let wasm_bytes = read(&bg)?;
    let wasm_name = format!("floorlight_web-{}.wasm", content_hash(&wasm_bytes));
    let js = String::from_utf8(read(&tmp.join("floorlight_web.js"))?).map_err(|e| e.to_string())?;
    if !js.contains("floorlight_web_bg.wasm") {
        return Err("the wasm-bindgen glue no longer names floorlight_web_bg.wasm".into());
    }
    let js = js.replace("floorlight_web_bg.wasm", &wasm_name);
    let js_name = format!("floorlight_web-{}.js", content_hash(js.as_bytes()));
    let html_path = root.join(if demo {
        "crates/web/demo.html"
    } else {
        "crates/web/index.html"
    });
    let index = String::from_utf8(read(&html_path)?)
        .map_err(|e| e.to_string())?
        .replace("{{JS}}", &js_name);

    let web = root.join("crates/hub/web");
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("index.html".into(), index.into_bytes()),
        (js_name.clone(), js.into_bytes()),
        (wasm_name.clone(), wasm_bytes),
    ];
    if demo {
        files.push((".nojekyll".into(), Vec::new()));
        // the link preview (1200×630, ADR 0053); a new name, so link caches fetch it again
        files.push((
            "og-preview.png".into(),
            read(&root.join("crates/web/demo-preview.png"))?,
        ));
    } else {
        files.push((
            "manifest.webmanifest".into(),
            read(&web.join("manifest.webmanifest"))?,
        ));
        files.push((
            "sw.js".into(),
            stamp_service_worker(
                &String::from_utf8(read(&web.join("sw.js"))?).map_err(|e| e.to_string())?,
                &content_hash(js_name.as_bytes()),
            )?
            .into_bytes(),
        ));
    }
    for icon in ["icon-192.png", "icon-512.png"] {
        files.push((
            format!("icons/{icon}"),
            read(&web.join("icons").join(icon))?,
        ));
    }
    let first_load = ["index.html", &js_name, &wasm_name, "manifest.webmanifest"];
    let mut first_load_gz = 0u64;
    let mut raw_total = 0u64;
    for (name, bytes) in &files {
        let gz = gzip(bytes)?;
        if first_load.contains(&name.as_str()) {
            first_load_gz += gz.len() as u64;
        }
        raw_total += bytes.len() as u64;
        write(&dist.join(name), bytes)?;
        if !demo {
            write(&dist.join(format!("{name}.gz")), &gz)?;
        }
    }
    let size = format!(
        "{{\n  \"first_load_gz_bytes\": {first_load_gz},\n  \"raw_bytes\": {raw_total},\n  \"profile\": \"{profile}\"\n}}\n"
    );
    write(&dist.join("size.json"), size.as_bytes())?;
    println!(
        "wrote {}: first load {:.2} MiB gzip ({:.2} MiB raw)",
        dist.display(),
        first_load_gz as f64 / 1048576.0,
        raw_total as f64 / 1048576.0
    );
    Ok(())
}

/// `first_load_gz_bytes` from `size.json`.
pub fn first_load(size_json: &str) -> Result<u64, String> {
    let v: serde_json::Value = serde_json::from_str(size_json).map_err(|e| e.to_string())?;
    v.get("first_load_gz_bytes")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "size.json has no first_load_gz_bytes".into())
}

/// Fails if the first load is above the budget.
pub fn size_check(size_json: &str) -> Result<u64, String> {
    let bytes = first_load(size_json)?;
    if bytes > FIRST_LOAD_BUDGET {
        Err(format!(
            "web first load is {:.2} MiB gzip, the budget is {:.2} MiB",
            bytes as f64 / 1048576.0,
            FIRST_LOAD_BUDGET as f64 / 1048576.0
        ))
    } else {
        Ok(bytes)
    }
}

pub fn web_size_check(root: &Path) -> Result<(), String> {
    let path: PathBuf = root.join("dist/size.json");
    let text = String::from_utf8(read(&path)?).map_err(|e| e.to_string())?;
    let bytes = size_check(&text)?;
    println!(
        "web first load: {:.2} MiB gzip (budget {:.2} MiB)",
        bytes as f64 / 1048576.0,
        FIRST_LOAD_BUDGET as f64 / 1048576.0
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindgen_version_must_match() {
        assert!(check_bindgen_version("wasm-bindgen 0.2.130\n").is_ok());
        let e = check_bindgen_version("wasm-bindgen 0.2.100").unwrap_err();
        assert!(
            e.contains("cargo install wasm-bindgen-cli --version 0.2.130"),
            "{e}"
        );
    }

    #[test]
    fn size_check_fails_above_the_budget() {
        let ok = format!("{{\"first_load_gz_bytes\": {FIRST_LOAD_BUDGET}}}");
        assert_eq!(size_check(&ok), Ok(FIRST_LOAD_BUDGET));
        let over = format!("{{\"first_load_gz_bytes\": {}}}", FIRST_LOAD_BUDGET + 1);
        assert!(size_check(&over).unwrap_err().contains("budget"));
        assert!(size_check("{}").is_err());
    }

    /// Review M12: the shipped worker names its cache after the build and prunes the
    /// caches of other builds.
    #[test]
    fn the_service_worker_cache_is_per_build() {
        let sw = include_str!("../../crates/hub/web/sw.js");
        let a = stamp_service_worker(sw, "0123456789abcdef").unwrap();
        assert!(a.contains(r#"const BUILD = "0123456789abcdef";"#), "{a}");
        assert!(!a.contains("{{BUILD}}"));
        assert!(a.contains("caches.delete"), "older builds are pruned");
        assert_ne!(a, stamp_service_worker(sw, "fedcba9876543210").unwrap());
        assert!(stamp_service_worker("const CACHE = 'x';", "1").is_err());
    }

    #[test]
    fn hashes_are_stable_and_content_based() {
        assert_eq!(content_hash(b"floorlight"), content_hash(b"floorlight"));
        assert_ne!(content_hash(b"a"), content_hash(b"b"));
        assert_eq!(content_hash(b"").len(), 16);
    }
}
