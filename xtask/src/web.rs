//! `cargo xtask web-build [--dev]`: the browser client in `dist/` (P3.3.1; completed with
//! optimisation, compression and the size gates in P3.3.3).

use std::path::Path;
use std::process::Command;

/// The `wasm-bindgen` crate version in `Cargo.lock`; the CLI must match it exactly.
pub const WASM_BINDGEN_VERSION: &str = "0.2.130";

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

pub fn web_build(root: &Path, args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut dev = false;
    for a in args {
        match a.as_str() {
            "--dev" => dev = true,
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

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut build = Command::new(cargo);
    build.current_dir(root).args([
        "build",
        "-p",
        "floorlight-web",
        "--target",
        "wasm32-unknown-unknown",
    ]);
    if !dev {
        build.arg("--release");
    }
    run(&mut build)?;
    let profile = if dev { "debug" } else { "release" };
    let wasm = root
        .join("target/wasm32-unknown-unknown")
        .join(profile)
        .join("floorlight_web.wasm");
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(&dist)
        .arg(&wasm))?;
    let index = root.join("crates/web/index.html");
    std::fs::copy(&index, dist.join("index.html"))
        .map_err(|e| format!("{}: {e}", index.display()))?;
    println!("wrote {}", dist.display());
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
}
