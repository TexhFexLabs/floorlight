//! `cargo xtask macos-app --bin <path>` (P7.7.2, D17): an unsigned `floorlight.app` in
//! `target/dist/` plus `floorlight-<version>-macos.zip`.
//!
//! Layout: `Contents/Info.plist` (from `packaging/macos/Info.plist`, version filled in)
//! `Contents/MacOS/floorlight` and `Contents/Resources/floorlight.icns` (the icon from
//! `cargo xtask brand`, P10.7.2).
//! Zipping shells out to `ditto` on macOS (keeps the bundle's metadata, as Apple
//! recommends) and to `zip` elsewhere, so xtask needs no zip crate.

use std::path::{Path, PathBuf};
use std::process::Command;

const BUNDLE_ID: &str = "io.github.texhfexlabs.floorlight";
const VERSION_SLOT: &str = "@VERSION@";

/// The template with every `@VERSION@` replaced by the numeric core of `version` (Apple
/// wants period-separated integers, so `1.0.0-rc.1` becomes `1.0.0`); fails if the
/// template has none or another bundle id (macOS keys settings and the keychain to it).
pub fn info_plist(template: &str, version: &str) -> Result<String, String> {
    if !template.contains(VERSION_SLOT) {
        return Err(format!("Info.plist template has no {VERSION_SLOT}"));
    }
    if !template.contains(&format!("<string>{BUNDLE_ID}</string>")) {
        return Err(format!(
            "Info.plist template lacks the bundle id {BUNDLE_ID}"
        ));
    }
    let core = version.split(['-', '+']).next().unwrap_or(version);
    Ok(template.replace(VERSION_SLOT, core))
}

/// Builds `out_dir/floorlight.app` from the binary; replaces an older bundle.
pub fn write_bundle(
    root: &Path,
    bin: &Path,
    version: &str,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    if !bin.is_file() {
        return Err(format!("{}: no such binary", bin.display()));
    }
    let template_path = root.join("packaging/macos/Info.plist");
    let template = std::fs::read_to_string(&template_path)
        .map_err(|e| format!("{}: {e}", template_path.display()))?;
    let app = out_dir.join("floorlight.app");
    if app.exists() {
        std::fs::remove_dir_all(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    }
    let macos = app.join("Contents/MacOS");
    std::fs::create_dir_all(&macos).map_err(|e| format!("{}: {e}", macos.display()))?;
    std::fs::write(
        app.join("Contents/Info.plist"),
        info_plist(&template, version)?,
    )
    .map_err(|e| format!("Info.plist: {e}"))?;
    let resources = app.join("Contents/Resources");
    std::fs::create_dir_all(&resources).map_err(|e| format!("{}: {e}", resources.display()))?;
    let icns = root.join(crate::brand::ICNS);
    std::fs::copy(&icns, resources.join("floorlight.icns"))
        .map_err(|e| format!("{}: {e}", icns.display()))?;
    let exe = macos.join("floorlight");
    std::fs::copy(bin, &exe).map_err(|e| format!("{}: {e}", bin.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("{}: {e}", exe.display()))?;
    }
    Ok(app)
}

/// Zips `out_dir/floorlight.app` into `out_dir/floorlight-<version>-macos.zip`.
pub fn zip_bundle(out_dir: &Path, version: &str) -> Result<PathBuf, String> {
    let zip = out_dir.join(format!("floorlight-{version}-macos.zip"));
    if zip.exists() {
        std::fs::remove_file(&zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    }
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("ditto");
        c.args(["-c", "-k", "--keepParent", "floorlight.app"])
            .arg(&zip);
        c
    } else {
        let mut c = Command::new("zip");
        c.args(["-q", "-r", "-y"]).arg(&zip).arg("floorlight.app");
        c
    };
    let status = cmd
        .current_dir(out_dir)
        .status()
        .map_err(|e| format!("zip: {e}"))?;
    if !status.success() {
        return Err(format!("zip failed ({status})"));
    }
    Ok(zip)
}

/// The CLI: `macos-app --bin <path>`.
pub fn macos_app(root: &Path, mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let mut bin = None;
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--bin" => bin = Some(PathBuf::from(it.next().ok_or("--bin needs a value")?)),
            other => return Err(format!("unknown flag `{other}`")),
        }
    }
    let bin = bin.ok_or("--bin is required")?;
    let version = crate::dist::repo_version(root)?;
    let out_dir = root.join("target/dist");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let app = write_bundle(root, &bin, &version, &out_dir)?;
    let zip = zip_bundle(&out_dir, &version)?;
    println!("wrote {} and {}", app.display(), zip.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> String {
        std::fs::read_to_string(crate::repo_root().join("packaging/macos/Info.plist")).unwrap()
    }

    /// The `<string>` right after `<key>{key}</key>`.
    fn value<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
        let rest = &plist[plist.find(&format!("<key>{key}</key>"))?..];
        let start = rest.find("<string>")? + "<string>".len();
        let end = rest.find("</string>")?;
        Some(&rest[start..end])
    }

    #[test]
    fn info_plist_has_version_and_bundle_id() {
        let plist = info_plist(&template(), "1.2.3").unwrap();
        assert_eq!(value(&plist, "CFBundleIdentifier"), Some(BUNDLE_ID));
        assert_eq!(value(&plist, "CFBundleShortVersionString"), Some("1.2.3"));
        assert_eq!(value(&plist, "CFBundleVersion"), Some("1.2.3"));
        assert_eq!(value(&plist, "CFBundleExecutable"), Some("floorlight"));
        assert_eq!(value(&plist, "CFBundlePackageType"), Some("APPL"));
        assert_eq!(value(&plist, "CFBundleIconFile"), Some("floorlight"));
        assert!(!plist.contains(VERSION_SLOT));
        assert!(info_plist("<plist/>", "1.0.0").is_err());
        assert!(info_plist("<string>@VERSION@</string>", "1.0.0").is_err());
    }

    /// The bundle carries the generated icon where `CFBundleIconFile` points (P10.7.2).
    #[test]
    fn macos_app_bundle_has_icon() {
        let out = std::env::temp_dir().join(format!("floorlight-app-icon-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let bin = out.join("fake-bin");
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        let app = write_bundle(&crate::repo_root(), &bin, "9.9.9", &out).unwrap();
        let icns = std::fs::read(app.join("Contents/Resources/floorlight.icns")).unwrap();
        assert_eq!(
            icns,
            std::fs::read(crate::repo_root().join(crate::brand::ICNS)).unwrap()
        );
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn prerelease_keeps_the_bundle_version_numeric() {
        // Apple wants period-separated integers there (P8.R.3: `1.0.0-rc.1`)
        let plist = info_plist(&template(), "1.0.0-rc.1").unwrap();
        assert_eq!(value(&plist, "CFBundleShortVersionString"), Some("1.0.0"));
        assert_eq!(value(&plist, "CFBundleVersion"), Some("1.0.0"));
    }

    #[test]
    fn bundle_has_plist_and_executable_and_zips() {
        use std::process::Command;
        let out = std::env::temp_dir().join(format!("floorlight-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let bin = out.join("fake-bin");
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        let app = write_bundle(&crate::repo_root(), &bin, "9.9.9", &out).unwrap();
        assert_eq!(app, out.join("floorlight.app"));
        let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
        assert_eq!(value(&plist, "CFBundleVersion"), Some("9.9.9"));
        let exe = app.join("Contents/MacOS/floorlight");
        assert!(exe.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
        // the cross containers of CI have no `zip`; the release job (macOS) uses `ditto`
        let tool = if cfg!(target_os = "macos") {
            "ditto"
        } else {
            "zip"
        };
        let has_tool = Command::new(tool)
            .arg("-h")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok();
        if has_tool {
            let zip = zip_bundle(&out, "9.9.9").unwrap();
            assert_eq!(zip, out.join("floorlight-9.9.9-macos.zip"));
            assert!(std::fs::metadata(&zip).unwrap().len() > 0);
        } else {
            eprintln!("`{tool}` not installed: the zip step is not tested here");
        }
        std::fs::remove_dir_all(&out).unwrap();
    }
}
