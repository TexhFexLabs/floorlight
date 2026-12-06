//! `cargo xtask dist --target <triple> --bin <path>` (P7.7.1): the release tarball
//! `target/dist/floorlight-<version>-<target>.tar.gz`.
//!
//! The archive has one top-level directory `floorlight-<version>-<target>/` with the
//! binary, the licences, README, CHANGELOG and `packaging/systemd/` plus `packaging/udev/`
//! (the kiosk guide installs both from those paths). Packing shells out to the system
//! `tar`, so xtask needs no tar crate.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Top-level files copied from the repo root.
const ROOT_FILES: [&str; 4] = ["LICENSE-APACHE", "LICENSE-MIT", "README.md", "CHANGELOG.md"];
/// Repo directories whose files go into the archive under the same relative path.
const PACKAGING_DIRS: [&str; 3] = ["packaging/linux", "packaging/systemd", "packaging/udev"];

/// The workspace version from the root `Cargo.toml` (`[workspace.package] version`).
pub fn workspace_version(cargo_toml: &str) -> Result<String, String> {
    let doc: toml::Table = toml::from_str(cargo_toml).map_err(|e| format!("Cargo.toml: {e}"))?;
    doc.get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "Cargo.toml has no [workspace.package] version".to_string())
}

/// The workspace version of the repo at `root`.
pub fn repo_version(root: &Path) -> Result<String, String> {
    let path = root.join("Cargo.toml");
    let doc = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    workspace_version(&doc)
}

/// `floorlight-<version>-<target>`: the archive's top-level directory and file stem.
pub fn archive_stem(version: &str, target: &str) -> String {
    format!("floorlight-{version}-{target}")
}

/// Every file of the archive as (source, path inside the top-level directory), sorted
/// by the archive path. The binary is always `floorlight`.
pub fn layout(root: &Path, bin: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let mut files = vec![(bin.to_path_buf(), "floorlight".to_string())];
    for name in ROOT_FILES {
        let src = root.join(name);
        if !src.is_file() {
            return Err(format!("{} is missing", src.display()));
        }
        files.push((src, name.to_string()));
    }
    for dir in PACKAGING_DIRS {
        let entries = std::fs::read_dir(root.join(dir)).map_err(|e| format!("{dir}: {e}"))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("{dir}: {e}"))?.path();
            if path.is_file() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| format!("{}: not UTF-8", path.display()))?;
                files.push((path.clone(), format!("{dir}/{name}")));
            }
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(files)
}

/// Stages the layout under `out_dir/<stem>/` and packs `out_dir/<stem>.tar.gz`.
pub fn write_tarball(
    root: &Path,
    bin: &Path,
    version: &str,
    target: &str,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    if !bin.is_file() {
        return Err(format!("{}: no such binary", bin.display()));
    }
    let stem = archive_stem(version, target);
    let stage = out_dir.join(&stem);
    if stage.exists() {
        std::fs::remove_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    }
    for (src, rel) in layout(root, bin)? {
        let dst = stage.join(&rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::copy(&src, &dst).map_err(|e| format!("{} → {rel}: {e}", src.display()))?;
        set_mode(&dst, if rel == "floorlight" { 0o755 } else { 0o644 })?;
    }
    let archive = out_dir.join(format!("{stem}.tar.gz"));
    let status = Command::new("tar")
        // no AppleDouble `._*` files from macOS' bsdtar
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(out_dir)
        .arg(&stem)
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    if !status.success() {
        return Err(format!("tar failed ({status})"));
    }
    std::fs::remove_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    Ok(archive)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> Result<(), String> {
    Ok(())
}

/// The CLI: `dist --target <triple> --bin <path>`.
pub fn dist(root: &Path, mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let (mut target, mut bin) = (None, None);
    while let Some(flag) = it.next() {
        let mut v = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--target" => target = Some(v()?),
            "--bin" => bin = Some(PathBuf::from(v()?)),
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let target = target.ok_or("--target is required")?;
    let bin = bin.ok_or("--bin is required")?;
    let out_dir = root.join("target/dist");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let archive = write_tarball(root, &bin, &repo_version(root)?, &target, &out_dir)?;
    println!("wrote {}", archive.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        crate::repo_root()
    }

    #[test]
    fn version_comes_from_the_workspace_package() {
        let doc = "[workspace]\nmembers = []\n[workspace.package]\nversion = \"1.2.3\"\n";
        assert_eq!(workspace_version(doc).unwrap(), "1.2.3");
        assert!(workspace_version("[package]\nversion = \"1.0.0\"\n").is_err());
        // the real manifest has one, and xtask inherits it
        assert_eq!(repo_version(&root()).unwrap(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn archive_is_named_by_version_and_target() {
        assert_eq!(
            archive_stem("1.0.0", "aarch64-unknown-linux-gnu"),
            "floorlight-1.0.0-aarch64-unknown-linux-gnu"
        );
    }

    #[test]
    fn layout_has_binary_licences_docs_and_units() {
        let files = layout(&root(), Path::new("/tmp/some/floorlight")).unwrap();
        let names: Vec<&str> = files.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "CHANGELOG.md",
                "LICENSE-APACHE",
                "LICENSE-MIT",
                "README.md",
                "floorlight",
                "packaging/linux/floorlight.desktop",
                "packaging/linux/floorlight.png",
                "packaging/systemd/floorlight-hub.service",
                "packaging/systemd/floorlight-kiosk.service",
                "packaging/udev/90-floorlight-backlight.rules",
            ]
        );
        assert_eq!(files[4].0, Path::new("/tmp/some/floorlight"));
    }

    #[test]
    fn tarball_has_one_top_level_directory_with_the_layout() {
        let out = std::env::temp_dir().join(format!("floorlight-dist-test-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let bin = out.join("fake-bin");
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        let archive = write_tarball(&root(), &bin, "9.9.9", "x86_64-unknown-linux-gnu", &out)
            .expect("tarball");
        assert_eq!(
            archive.file_name().unwrap(),
            "floorlight-9.9.9-x86_64-unknown-linux-gnu.tar.gz"
        );
        let listing = Command::new("tar")
            .arg("-tzf")
            .arg(&archive)
            .output()
            .unwrap();
        assert!(listing.status.success());
        let listing = String::from_utf8(listing.stdout).unwrap();
        let mut entries: Vec<&str> = listing
            .lines()
            .filter(|l| !l.ends_with('/'))
            .map(|l| l.trim_start_matches("./"))
            .collect();
        entries.sort_unstable();
        let stem = "floorlight-9.9.9-x86_64-unknown-linux-gnu/";
        assert!(entries.iter().all(|e| e.starts_with(stem)), "{entries:?}");
        assert!(entries.contains(&"floorlight-9.9.9-x86_64-unknown-linux-gnu/floorlight"));
        assert!(entries.contains(
            &"floorlight-9.9.9-x86_64-unknown-linux-gnu/packaging/systemd/floorlight-hub.service"
        ));
        assert_eq!(entries.len(), 10, "{entries:?}");
        // the staging directory is gone, only the archive stays
        assert!(
            !out.join("floorlight-9.9.9-x86_64-unknown-linux-gnu")
                .exists()
        );
        std::fs::remove_dir_all(&out).unwrap();
    }

    /// The desktop entry starts the app and names the icon the package installs.
    #[test]
    fn desktop_entry_names_the_icon() {
        let entry =
            std::fs::read_to_string(root().join("packaging/linux/floorlight.desktop")).unwrap();
        for line in [
            "[Desktop Entry]",
            "Type=Application",
            "Name=floorlight",
            "Exec=floorlight",
            "Icon=floorlight",
        ] {
            assert!(entry.lines().any(|l| l == line), "{line} missing");
        }
    }

    /// cargo-deb runs only in the release workflow, so a renamed unit would surface late:
    /// every asset of `[package.metadata.deb]` except the built binary exists, and both
    /// units ship.
    #[test]
    fn deb_assets_exist() {
        let app = root().join("crates/app");
        let doc: toml::Table =
            toml::from_str(&std::fs::read_to_string(app.join("Cargo.toml")).unwrap()).unwrap();
        let deb = &doc["package"]["metadata"]["deb"];
        assert_eq!(deb["name"].as_str(), Some("floorlight"));
        let assets = deb["assets"].as_array().unwrap();
        let mut dests = Vec::new();
        for asset in assets {
            let asset = asset.as_array().unwrap();
            let src = asset[0].as_str().unwrap();
            // a destination ending in `/` keeps the source's file name (cargo-deb)
            let dest = asset[1].as_str().unwrap();
            dests.push(if dest.ends_with('/') {
                format!("{dest}{}", src.rsplit('/').next().unwrap())
            } else {
                dest.to_string()
            });
            if src != "target/release/floorlight" {
                assert!(app.join(src).is_file(), "deb asset {src} is missing");
            }
        }
        for want in [
            "usr/bin/floorlight",
            "lib/systemd/system/floorlight-hub.service",
            "lib/systemd/system/floorlight-kiosk.service",
            "lib/udev/rules.d/90-floorlight-backlight.rules",
            "usr/share/applications/floorlight.desktop",
            "usr/share/icons/hicolor/256x256/apps/floorlight.png",
        ] {
            assert!(dests.iter().any(|d| d == want), "{want} not in {dests:?}");
        }
    }

    /// dpkg-shlibdeps on the amd64 runner cannot see the arm64 libc, so `$auto` left the
    /// arm64 `.deb` without `Depends` (rc.4). The `arm64` variant names it explicitly,
    /// keeps the package name, and the release job uses it for aarch64.
    #[test]
    fn arm64_deb_variant_depends_on_libc() {
        let app = root().join("crates/app");
        let doc: toml::Table =
            toml::from_str(&std::fs::read_to_string(app.join("Cargo.toml")).unwrap()).unwrap();
        let variant = &doc["package"]["metadata"]["deb"]["variants"]["arm64"];
        assert_eq!(variant["name"].as_str(), Some("floorlight"));
        assert_eq!(variant["depends"].as_str(), Some("libc6 (>= 2.31)"));
        let release =
            std::fs::read_to_string(root().join(".github/workflows/release.yml")).unwrap();
        assert!(
            release.contains("deb-variant: arm64") && release.contains("matrix.deb-variant"),
            "release.yml must build the aarch64 .deb with --variant arm64"
        );
    }

    #[test]
    fn missing_binary_is_an_error() {
        let err = write_tarball(
            &root(),
            Path::new("/nonexistent/floorlight"),
            "1.0.0",
            "x",
            &std::env::temp_dir(),
        )
        .unwrap_err();
        assert!(err.contains("no such binary"), "{err}");
    }
}
