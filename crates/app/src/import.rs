//! House import (P2.4.2): picks the importer by file extension.

use std::path::Path;

use floorlight_house::import::{Import, ImportError, Importer};

/// Largest file read for an import (Sweet Home 3D files with textures can be large).
pub const MAX_FILE_BYTES: u64 = 256 << 20;

/// Imports a file with the importer for its extension (case-insensitive).
pub fn import_file(path: &Path) -> Result<Import, ImportError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    let sh3d = floorlight_house::import::sh3d::Sh3dImporter::default();
    let importers: [&dyn Importer; 1] = [&sh3d];
    let importer = importers
        .iter()
        .find(|i| i.extensions().contains(&ext.as_str()))
        .ok_or_else(|| ImportError::Unsupported(ext.clone()))?;
    let bytes =
        std::fs::read(path).map_err(|e| ImportError::Xml(format!("{}: {e}", path.display())))?;
    importer.import(&bytes)
}

/// `houses/<slug of the file name>.ron`, with `-2`, `-3`, … so nothing is overwritten.
pub fn new_house_path(houses: &Path, source: &Path) -> std::path::PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut slug = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = match slug.trim_end_matches('-') {
        "" => "imported",
        s => s,
    }
    .to_owned();
    (1..)
        .map(|n| {
            let name = if n == 1 {
                format!("{slug}.ron")
            } else {
                format!("{slug}-{n}.ron")
            };
            houses.join(name)
        })
        .find(|p| !p.exists())
        .expect("a free name exists")
}

/// Where `floorlight import` writes (P3.1.6).
pub struct ImportTargets<'a> {
    pub houses_dir: &'a Path,
    pub config_dir: &'a Path,
    pub hub_dir: &'a Path,
    pub credentials: &'a Path,
    pub hub_toml: &'a Path,
}

/// Largest file inside a bundle.
const MAX_ENTRY_BYTES: u64 = 64 << 20;

/// The lock every core host (`standalone`, `hub`, `hub+app`: the roles that own the house
/// file, plan D2) holds on `hub/lock` for its lifetime (an OS file lock, so a crash never
/// leaves it stuck). `floorlight import` refuses while it is held (review N4).
pub fn hold_hub_lock(hub_dir: &Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(hub_dir).map_err(|e| format!("{}: {e}", hub_dir.display()))?;
    let path = hub_dir.join("lock");
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("a running floorlight (standalone or hub) holds hub/lock; stop it first".into())
        }
        Err(std::fs::TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}

/// `floorlight import <file> [--with-secrets]`, without a window or a running hub:
/// `.ron` (validated), `.sh3` (converted) or a `.floorlight` bundle (SPEC §10.3). Returns
/// one line per thing done.
pub fn import_cli(
    file: &Path,
    with_secrets: bool,
    to: &ImportTargets<'_>,
) -> Result<Vec<String>, String> {
    // held only while importing; a running hub makes this fail
    let _lock = hold_hub_lock(to.hub_dir)?;
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "ron" => {
            let text =
                std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
            let out = write_house(to.houses_dir, file, &text)?;
            Ok(vec![format!("house imported to {}", out.display())])
        }
        "floorlight" => import_bundle(file, with_secrets, to),
        _ => {
            let imp = import_file(file).map_err(|e| format!("{}: {e}", file.display()))?;
            let text = floorlight_house::model::to_ron_string(&imp.house);
            let out = write_house(to.houses_dir, file, &text)?;
            Ok(vec![format!("house converted to {}", out.display())])
        }
    }
}

/// Validates a house document and writes it as a new file in `houses`.
fn write_house(houses: &Path, name: &Path, text: &str) -> Result<std::path::PathBuf, String> {
    floorlight_house::model::from_ron_str(text)
        .map_err(|e| format!("{} is not a valid house: {e}", name.display()))?;
    std::fs::create_dir_all(houses).map_err(|e| format!("{}: {e}", houses.display()))?;
    let out = new_house_path(houses, name);
    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(out)
}

fn import_bundle(
    file: &Path,
    with_secrets: bool,
    to: &ImportTargets<'_>,
) -> Result<Vec<String>, String> {
    use std::io::Read;
    let f = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("not a bundle: {e}"))?;
    // every name first: one unsafe entry refuses the whole bundle (zip slip)
    let mut names = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = e.enclosed_name() else {
            let raw = e.name().map(|n| n.into_owned()).unwrap_or_default();
            return Err(format!("unsafe path in the bundle: {raw}"));
        };
        if e.size() > MAX_ENTRY_BYTES {
            return Err(format!("{} is too large", name.display()));
        }
        names.push((i, name, e.is_dir()));
    }
    let mut read = |i: usize| -> Result<Vec<u8>, String> {
        let mut e = zip.by_index(i).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        e.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    };
    let manifest = names
        .iter()
        .find(|(_, n, _)| n.as_os_str() == "manifest.toml")
        .ok_or("the bundle has no manifest.toml")?;
    let manifest = String::from_utf8(read(manifest.0)?).map_err(|e| e.to_string())?;
    let format = manifest
        .parse::<toml::Table>()
        .map_err(|e| format!("manifest.toml: {e}"))?
        .get("format")
        .and_then(toml::Value::as_integer);
    if format != Some(1) {
        return Err(format!(
            "unsupported bundle format {format:?} (this version reads 1)"
        ));
    }
    let mut report = Vec::new();
    for (i, name, dir) in &names {
        if *dir {
            continue;
        }
        let mut parts = name.components();
        let first = parts
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        let rest: std::path::PathBuf = parts.collect();
        match (first.as_deref(), rest.as_os_str().is_empty()) {
            (Some("manifest.toml"), true) => {}
            (Some("houses"), false) if rest.extension().is_some_and(|e| e == "ron") => {
                let text = String::from_utf8(read(*i)?).map_err(|e| e.to_string())?;
                let out = write_house(to.houses_dir, &rest, &text)?;
                report.push(format!("house imported to {}", out.display()));
            }
            (Some("themes"), false) => {
                let out = to.config_dir.join("themes").join(&rest);
                if out.exists() {
                    report.push(format!("theme {} exists; kept", rest.display()));
                    continue;
                }
                if let Some(d) = out.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                std::fs::write(&out, read(*i)?).map_err(|e| e.to_string())?;
                report.push(format!("theme imported to {}", out.display()));
            }
            (Some("config.toml"), true) => {
                let bytes = read(*i)?;
                String::from_utf8(bytes.clone())
                    .ok()
                    .and_then(|t| t.parse::<toml::Table>().ok())
                    .ok_or("config.toml in the bundle is not valid TOML")?;
                let target = to.config_dir.join("config.toml");
                if target.exists() {
                    let unix = crate::hub_cli::unix_ms() / 1000;
                    let bak = to.config_dir.join(format!("config.toml.bak-{unix}"));
                    std::fs::copy(&target, &bak).map_err(|e| e.to_string())?;
                    report.push(format!("previous config kept as {}", bak.display()));
                }
                floorlight_hub::store::write_private(&target, &bytes).map_err(|e| e.to_string())?;
                let unix = crate::hub_cli::unix_ms() / 1000;
                crate::config::split_settings(&target, to.hub_toml, unix)
                    .map_err(|e| e.to_string())?;
                report.push("settings imported".into());
            }
            (Some("credentials.toml"), true) if with_secrets => {
                let bytes = read(*i)?;
                floorlight_hub::store::write_private(to.credentials, &bytes)
                    .map_err(|e| e.to_string())?;
                report.push(format!(
                    "credentials imported to {}",
                    to.credentials.display()
                ));
            }
            (Some("credentials.toml"), true) => {
                report.push("credentials skipped (use --with-secrets to import them)".into());
            }
            _ => report.push(format!("ignored {}", name.display())),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_extension() {
        let dir = std::env::temp_dir().join(format!("floorlight-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert!(matches!(import_file(&txt), Err(ImportError::Unsupported(e)) if e == "txt"));
        // upper case works and reaches the SH3D importer (which rejects the non-zip)
        let sh3 = dir.join("HOUSE.SH3");
        std::fs::write(&sh3, b"not a zip").unwrap();
        assert!(matches!(import_file(&sh3), Err(ImportError::NotAZip(_))));
    }

    #[test]
    fn slug_for_the_new_house_file() {
        let dir = std::env::temp_dir().join(format!("floorlight-slug-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = new_house_path(&dir, Path::new("/media/usb/My Flat (2024).sh3"));
        assert_eq!(p.file_name().unwrap(), "my-flat-2024.ron");
        std::fs::write(&p, b"x").unwrap();
        let p2 = new_house_path(&dir, Path::new("my flat 2024.sh3"));
        assert_eq!(
            p2.file_name().unwrap(),
            "my-flat-2024-2.ron",
            "never overwrites"
        );
    }
}
