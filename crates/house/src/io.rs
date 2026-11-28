//! Loading and saving house files (feature `fs`; not available on wasm32).
//!
//! No migration exists yet (schema 1 is the first). When the first one lands, `load` must
//! write a backup of the original file before migrating (SPEC §10.1, P6.1.3).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::model::{House, HouseError, from_ron_str, to_ron_string};

fn io_err(path: &Path, e: &std::io::Error) -> HouseError {
    HouseError::Io(format!("{}: {e}", path.display()))
}

/// Reads, migrates and validates a house file.
pub fn load(path: &Path) -> Result<House, HouseError> {
    let text = std::fs::read_to_string(path).map_err(|e| io_err(path, &e))?;
    from_ron_str(&text)
}

/// Writes a house file atomically: a temp file next to the target, then a rename.
/// A crash or error mid-write leaves the previous file untouched.
pub fn save(path: &Path, h: &House) -> Result<(), HouseError> {
    let text = to_ron_string(h);
    write_atomic(path, |f| f.write_all(text.as_bytes()))
}

fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "house".into(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.tmp-{}", std::process::id()))
}

fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<(), HouseError> {
    let tmp = temp_path(path);
    let result = (|| {
        let mut f = File::create(&tmp)?;
        write(&mut f)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(io_err(path, &e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("floorlight-house-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn minimal() -> House {
        load(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/houses/minimal.ron"
        )))
        .unwrap()
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = tempdir("roundtrip");
        let path = dir.join("home.ron");
        save(&path, &minimal()).unwrap();
        assert_eq!(load(&path).unwrap(), minimal());
        // overwrite works too
        save(&path, &minimal()).unwrap();
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no temp file left behind"
        );
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempdir("atomic");
        let path = dir.join("home.ron");
        std::fs::write(&path, "previous content").unwrap();
        let err = write_atomic(&path, |f| {
            f.write_all(b"half a hou")?;
            Err(std::io::Error::other("forced failure"))
        })
        .unwrap_err();
        assert!(matches!(err, HouseError::Io(ref m) if m.contains("forced failure")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous content");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "temp file removed"
        );
    }

    #[test]
    fn load_missing_file_is_io_error_with_path() {
        let path = tempdir("missing").join("nope.ron");
        assert!(matches!(load(&path), Err(HouseError::Io(ref m)) if m.contains("nope.ron")));
    }
}
