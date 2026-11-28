//! Loading and saving house files (feature `fs`; not available on wasm32).
//!
//! Saving keeps a backup of the previous version (the last [`BACKUP_KEEP`] per house), and
//! a file that needs a schema migration is backed up before it is migrated (SPEC §10.1,
//! §10.3). Daily backups and restore come with P6.1.3.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::model::{
    House, HouseError, SCHEMA_VERSION, from_ron_str, migrate, schema_of, to_ron_string, validate,
};

/// Backups kept per house file.
pub const BACKUP_KEEP: usize = 20;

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

fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "house".into(), |s| s.to_string_lossy().into_owned())
}

/// Copies `path` to `backups/<stem>.<unix ms>-<n>.ron` (names sort chronologically).
fn backup(path: &Path, backups: &Path) -> Result<PathBuf, HouseError> {
    std::fs::create_dir_all(backups).map_err(|e| io_err(backups, &e))?;
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let stem = stem(path);
    let target = (0..1000)
        .map(|n| backups.join(format!("{stem}.{ms:016}-{n:03}.ron")))
        .find(|p| !p.exists())
        .ok_or_else(|| HouseError::Io("too many backups in one millisecond".into()))?;
    std::fs::copy(path, &target).map_err(|e| io_err(&target, &e))?;
    Ok(target)
}

/// Deletes the oldest backups of `path` beyond `keep`; other houses' backups stay.
fn prune(path: &Path, backups: &Path, keep: usize) -> Result<(), HouseError> {
    let prefix = format!("{}.", stem(path));
    let mut mine: Vec<PathBuf> = std::fs::read_dir(backups)
        .map_err(|e| io_err(backups, &e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.ends_with(".ron")
                    && n.strip_prefix(&prefix).is_some_and(|rest| {
                        rest.trim_end_matches(".ron")
                            .chars()
                            .all(|c| c.is_ascii_digit() || c == '-')
                    })
            })
        })
        .collect();
    mine.sort();
    let extra = mine.len().saturating_sub(keep);
    for old in &mine[..extra] {
        std::fs::remove_file(old).map_err(|e| io_err(old, &e))?;
    }
    Ok(())
}

/// Saves atomically after copying the previous version (if any) to `backups/`, keeping the
/// newest `keep` backups of this house. Returns the backup written.
pub fn save_with_backup(
    path: &Path,
    h: &House,
    backups: &Path,
    keep: usize,
) -> Result<Option<PathBuf>, HouseError> {
    let b = if path.exists() {
        Some(backup(path, backups)?)
    } else {
        None
    };
    save(path, h)?;
    if b.is_some() {
        prune(path, backups, keep)?;
    }
    Ok(b)
}

/// Like [`load`], but backs the file up before a schema migration rewrites it in memory.
pub fn load_with_backup(path: &Path, backups: &Path) -> Result<House, HouseError> {
    load_with_backup_at(path, backups, SCHEMA_VERSION)
}

/// [`load_with_backup`] for a build that reads schema `current` (tests simulate a newer
/// schema with it).
pub fn load_with_backup_at(path: &Path, backups: &Path, current: u32) -> Result<House, HouseError> {
    let text = std::fs::read_to_string(path).map_err(|e| io_err(path, &e))?;
    let schema = schema_of(&text)?;
    if schema < current {
        backup(path, backups)?;
    }
    if current == SCHEMA_VERSION {
        return from_ron_str(&text);
    }
    let mut value: ron::Value =
        ron::from_str(&text).map_err(|e| HouseError::Parse(e.to_string()))?;
    for from in schema..current {
        value = migrate(from, value)?;
    }
    let house: House = value
        .into_rust()
        .map_err(|e| HouseError::Parse(e.to_string()))?;
    validate(&house)?;
    Ok(house)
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

    fn backups_of(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|r| r.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn backup_before_save() {
        let dir = tempdir("backup");
        let (path, backups) = (dir.join("home.ron"), dir.join("backups"));
        // nothing to back up the first time
        assert_eq!(
            save_with_backup(&path, &minimal(), &backups, BACKUP_KEEP).unwrap(),
            None
        );
        let mut edited = minimal();
        edited.name = "Edited".into();
        let b = save_with_backup(&path, &edited, &backups, BACKUP_KEEP)
            .unwrap()
            .expect("a backup of the previous file");
        assert_eq!(
            load(&b).unwrap(),
            minimal(),
            "the backup holds the old version"
        );
        assert_eq!(load(&path).unwrap().name, "Edited");
        assert!(
            b.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("home.")
        );
    }

    #[test]
    fn keeps_last_20() {
        assert_eq!(BACKUP_KEEP, 20);
        let dir = tempdir("rotate");
        let (path, backups) = (dir.join("home.ron"), dir.join("backups"));
        let mut h = minimal();
        for i in 0..26 {
            h.name = format!("v{i}");
            save_with_backup(&path, &h, &backups, BACKUP_KEEP).unwrap();
        }
        let list = backups_of(&backups);
        assert_eq!(list.len(), 20);
        // names sort chronologically; the newest is the version before the last save
        assert_eq!(load(list.last().unwrap()).unwrap().name, "v24");
        // other houses' backups are left alone
        std::fs::write(backups.join("other.123.ron"), "x").unwrap();
        save_with_backup(&path, &h, &backups, BACKUP_KEEP).unwrap();
        assert!(backups.join("other.123.ron").exists());
    }

    #[test]
    fn crash_during_temp_write_keeps_old_file() {
        let dir = tempdir("crash");
        let path = dir.join("home.ron");
        save(&path, &minimal()).unwrap();
        let text = to_ron_string(&minimal());
        let err = write_atomic(&path, |f| {
            f.write_all(&text.as_bytes()[..text.len() / 2])?;
            Err(std::io::Error::other("power cut"))
        });
        assert!(err.is_err());
        assert_eq!(
            load(&path).unwrap(),
            minimal(),
            "the old house still parses"
        );
        assert_eq!(backups_of(&dir).len(), 1, "no temp file left");
    }

    #[test]
    fn migration_writes_backup_first() {
        let dir = tempdir("migrate");
        let (path, backups) = (dir.join("home.ron"), dir.join("backups"));
        save(&path, &minimal()).unwrap();
        // the current schema: no backup
        load_with_backup(&path, &backups).unwrap();
        assert!(backups_of(&backups).is_empty());
        // pretend this build reads schema 2: a schema-1 file is backed up before the
        // migration runs (which fails here: no 1 → 2 migration exists yet)
        let r = load_with_backup_at(&path, &backups, 2);
        assert!(r.is_err());
        assert_eq!(backups_of(&backups).len(), 1);
    }

    #[test]
    fn load_missing_file_is_io_error_with_path() {
        let path = tempdir("missing").join("nope.ron");
        assert!(matches!(load(&path), Err(HouseError::Io(ref m)) if m.contains("nope.ron")));
    }
}
