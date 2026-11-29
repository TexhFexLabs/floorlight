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
