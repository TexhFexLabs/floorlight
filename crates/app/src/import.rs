//! House import (P2.4.2): picks the importer by file extension.

use std::path::Path;

use floorlight_house::import::{Import, ImportError, Importer};

/// Largest file read for an import (Sweet Home 3D files with textures can be large).
pub const MAX_FILE_BYTES: u64 = 256 << 20;

/// Imports a file with the importer for its extension (case-insensitive): a Sweet Home 3D
/// plan, or a floorlight house file (`.ron`, P8.R.4).
pub fn import_file(path: &Path) -> Result<Import, ImportError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if ext == "ron" {
        return import_ron(path);
    }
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

/// A floorlight house file as it is, with its counts as the report.
fn import_ron(path: &Path) -> Result<Import, ImportError> {
    let size = std::fs::metadata(path)
        .map_err(|e| ImportError::Xml(format!("{}: {e}", path.display())))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(ImportError::TooLarge(path.display().to_string()));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| ImportError::Xml(format!("{}: {e}", path.display())))?;
    let house = floorlight_house::model::from_ron_str(&text).map_err(ImportError::Invalid)?;
    let mut report = floorlight_house::import::ImportReport::default();
    for f in &house.floors {
        report.floors += 1;
        report.walls += f.walls.len() as u32;
        report.openings += f.walls.iter().map(|w| w.openings.len() as u32).sum::<u32>();
        report.rooms += f.rooms.len() as u32;
        report.objects += f.objects.len() as u32;
    }
    Ok(Import { house, report })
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
        "floorlight" => {
            let size = std::fs::metadata(file)
                .map_err(|e| format!("{}: {e}", file.display()))?
                .len();
            if size > crate::bundle::MAX_BUNDLE_BYTES {
                return Err(format!("{} is too large", file.display()));
            }
            let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            let b = crate::bundle::read(&bytes).map_err(|e| e.to_string())?;
            let unix_s = crate::hub_cli::unix_ms() / 1000;
            // the command line speaks English
            let en = floorlight_ui::i18n::I18n::new("en");
            crate::bundle::apply(&b, with_secrets, to, unix_s)
                .map(|notes| notes.iter().map(|n| en.notice(n)).collect())
                .map_err(|n| en.notice(&n))
        }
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

    /// P8.R.4: the first-run card offers a floorlight house file; a `.ron` imports as is,
    /// with its counts in the report.
    #[test]
    fn a_ron_house_imports() {
        let dir = std::env::temp_dir().join(format!("floorlight-ron-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ron = dir.join("home.RON");
        std::fs::write(&ron, include_str!("../../../examples/houses/minimal.ron")).unwrap();
        let imp = import_file(&ron).unwrap();
        assert_eq!(imp.report.rooms, 1);
        assert_eq!(
            imp.report.objects as usize,
            imp.house.floors[0].objects.len()
        );
        let bad = dir.join("bad.ron");
        std::fs::write(&bad, b"House(").unwrap();
        assert!(import_file(&bad).is_err());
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
