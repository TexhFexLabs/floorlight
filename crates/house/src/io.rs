//! Loading and saving house files (feature `fs`; not available on wasm32).
//!
//! Saving keeps a backup of the previous version (the last [`BACKUP_KEEP`] per house), and
//! a file that needs a schema migration is backed up before it is migrated (SPEC §10.1,
//! §10.3). P6.1.3 adds one daily backup per house kept for [`DAILY_KEEP_DAYS`] days, a
//! size cap over the whole backups directory and restoring a listed backup.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::model::{
    House, HouseError, SCHEMA_VERSION, from_ron_str, migrate, schema_of, to_ron_string, validate,
};

/// Backups kept per house file.
pub const BACKUP_KEEP: usize = 20;
/// Days a daily backup is kept (P6.1.3).
pub const DAILY_KEEP_DAYS: u64 = 14;
/// All backups together stay below this (oldest removed first; P6.1.3).
pub const BACKUP_CAP_BYTES: u64 = 50 << 20;

/// How a backup came to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupKind {
    /// Before a save (the last [`BACKUP_KEEP`]).
    Rolling,
    /// The first save of a day.
    Daily,
    /// Before a schema migration.
    Migration,
}

/// One listed backup of a house.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupInfo {
    /// The file name inside the backups directory.
    pub name: String,
    /// When it was taken (Unix ms; a daily one: midnight UTC of its day).
    pub unix_ms: u64,
    pub kind: BackupKind,
    pub bytes: u64,
}

/// (year, month, day) in UTC for Unix seconds (civil-from-days).
pub fn ymd(unix_s: u64) -> (i64, u32, u32) {
    let z = (unix_s / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Days since 1970-01-01 of a civil date (days-from-civil).
fn days_from(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Splits `<stem>.<rest>.ron` into its stem, kind and time (ms); `None` for other files.
fn parse_backup(name: &str) -> Option<(&str, BackupKind, u64)> {
    let (stem, rest) = name.strip_suffix(".ron")?.rsplit_once('.')?;
    if let Some(date) = rest.strip_prefix("daily-") {
        if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (y, m, d) = (
            date[..4].parse().ok()?,
            date[4..6].parse().ok()?,
            date[6..].parse().ok()?,
        );
        let days = u64::try_from(days_from(y, m, d)).ok()?;
        return Some((stem, BackupKind::Daily, days * 86_400_000));
    }
    if let Some(ms) = rest.strip_prefix("migrate-") {
        return Some((stem, BackupKind::Migration, ms.parse().ok()?));
    }
    let (ms, n) = rest.split_once('-')?;
    if !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((stem, BackupKind::Rolling, ms.parse().ok()?))
}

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
fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn backup(path: &Path, backups: &Path) -> Result<PathBuf, HouseError> {
    std::fs::create_dir_all(backups).map_err(|e| io_err(backups, &e))?;
    let ms = now_ms();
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
/// newest `keep` backups of this house, one daily backup for [`DAILY_KEEP_DAYS`] days and
/// the whole directory under [`BACKUP_CAP_BYTES`]. Returns the backup written.
pub fn save_with_backup(
    path: &Path,
    h: &House,
    backups: &Path,
    keep: usize,
) -> Result<Option<PathBuf>, HouseError> {
    let now_s = u64::try_from(now_ms() / 1000).unwrap_or(0);
    save_with_backup_at(path, h, backups, keep, now_s)
}

/// [`save_with_backup`] at a given wall clock (Unix seconds; tests).
pub fn save_with_backup_at(
    path: &Path,
    h: &House,
    backups: &Path,
    keep: usize,
    now_s: u64,
) -> Result<Option<PathBuf>, HouseError> {
    let b = if path.exists() {
        let b = backup(path, backups)?;
        daily(path, backups, now_s)?;
        Some(b)
    } else {
        None
    };
    save(path, h)?;
    if b.is_some() {
        prune(path, backups, keep)?;
        enforce_cap(backups, BACKUP_CAP_BYTES)?;
    }
    Ok(b)
}

/// The day's first save keeps the previous version as `<stem>.daily-YYYYMMDD.ron`; dailies
/// older than [`DAILY_KEEP_DAYS`] go.
fn daily(path: &Path, backups: &Path, now_s: u64) -> Result<(), HouseError> {
    let (y, m, d) = ymd(now_s);
    let stem = stem(path);
    let target = backups.join(format!("{stem}.daily-{y:04}{m:02}{d:02}.ron"));
    if !target.exists() {
        std::fs::copy(path, &target).map_err(|e| io_err(&target, &e))?;
    }
    let today_ms = (now_s / 86_400) * 86_400_000;
    let oldest_kept = today_ms.saturating_sub((DAILY_KEEP_DAYS - 1) * 86_400_000);
    for e in std::fs::read_dir(backups)
        .map_err(|e| io_err(backups, &e))?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some((s, BackupKind::Daily, ms)) = parse_backup(&name)
            && s == stem
            && ms < oldest_kept
        {
            std::fs::remove_file(e.path()).map_err(|err| io_err(&e.path(), &err))?;
        }
    }
    Ok(())
}

/// Removes the oldest backups until the directory holds at most `cap` bytes; the newest
/// backup of each house always stays. Returns the bytes removed.
pub fn enforce_cap(backups: &Path, cap: u64) -> Result<u64, HouseError> {
    let mut all: Vec<(String, BackupKind, u64, u64, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(backups)
        .map_err(|e| io_err(backups, &e))?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((stem, kind, ms)) = parse_backup(&name) else {
            continue;
        };
        let bytes = e.metadata().map_or(0, |m| m.len());
        all.push((stem.to_owned(), kind, ms, bytes, e.path()));
    }
    let mut total: u64 = all.iter().map(|b| b.3).sum();
    if total <= cap {
        return Ok(0);
    }
    // the newest file per house is kept, whatever the cap
    let mut newest: std::collections::BTreeMap<&str, (u64, &Path)> = Default::default();
    for (stem, _, ms, _, p) in &all {
        let e = newest.entry(stem.as_str()).or_insert((*ms, p.as_path()));
        if (*ms, p.as_path()) > *e {
            *e = (*ms, p.as_path());
        }
    }
    let keep: Vec<PathBuf> = newest.values().map(|(_, p)| p.to_path_buf()).collect();
    all.sort_by(|a, b| a.2.cmp(&b.2).then(a.4.cmp(&b.4)));
    let mut removed = 0;
    for (_, _, _, bytes, p) in &all {
        if total <= cap {
            break;
        }
        if keep.contains(p) {
            continue;
        }
        std::fs::remove_file(p).map_err(|e| io_err(p, &e))?;
        total -= bytes;
        removed += bytes;
    }
    Ok(removed)
}

/// The backups of the house at `path`, newest first.
pub fn list_backups(path: &Path, backups: &Path) -> Result<Vec<BackupInfo>, HouseError> {
    let stem = stem(path);
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir(backups) else {
        return Ok(out);
    };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some((s, kind, ms)) = parse_backup(&name)
            && s == stem
        {
            out.push(BackupInfo {
                bytes: e.metadata().map_or(0, |m| m.len()),
                name,
                unix_ms: ms,
                kind,
            });
        }
    }
    out.sort_by(|a, b| b.unix_ms.cmp(&a.unix_ms).then(b.name.cmp(&a.name)));
    Ok(out)
}

/// Restores backup `name` of the house at `path`: the current file is backed up first.
/// Refuses names with a path, of another house, or not listed.
pub fn restore_backup(
    path: &Path,
    backups: &Path,
    name: &str,
    now_s: u64,
) -> Result<House, HouseError> {
    let bad = || HouseError::Io(format!("{name}: not a backup of this house"));
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(bad());
    }
    if !list_backups(path, backups)?.iter().any(|b| b.name == name) {
        return Err(bad());
    }
    let house = load(&backups.join(name))?;
    save_with_backup_at(path, &house, backups, BACKUP_KEEP, now_s)?;
    Ok(house)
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
        std::fs::create_dir_all(backups).map_err(|e| io_err(backups, &e))?;
        let target = backups.join(format!("{}.migrate-{:016}.ron", stem(path), now_ms()));
        std::fs::copy(path, &target).map_err(|e| io_err(&target, &e))?;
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

    const DAY: u64 = 86_400;
    /// 2026-11-30 12:00 UTC
    const NOON: u64 = 1_796_040_000;

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn daily_backup_once_per_day() {
        let d = tempdir("daily");
        let (path, backups) = (d.join("home.ron"), d.join("backups"));
        save(&path, &minimal()).unwrap();
        save_with_backup_at(&path, &minimal(), &backups, BACKUP_KEEP, NOON).unwrap();
        save_with_backup_at(&path, &minimal(), &backups, BACKUP_KEEP, NOON + 60).unwrap();
        let daily = |dir: &Path| {
            names(dir)
                .into_iter()
                .filter(|n| n.contains(".daily-"))
                .collect::<Vec<_>>()
        };
        assert_eq!(daily(&backups), ["home.daily-20261130.ron"]);
        save_with_backup_at(&path, &minimal(), &backups, BACKUP_KEEP, NOON + DAY).unwrap();
        assert_eq!(
            daily(&backups),
            ["home.daily-20261130.ron", "home.daily-20261201.ron"]
        );
    }

    #[test]
    fn dailies_older_than_14_days_are_pruned() {
        let d = tempdir("daily-prune");
        let (path, backups) = (d.join("home.ron"), d.join("backups"));
        save(&path, &minimal()).unwrap();
        for day in 0..20 {
            save_with_backup_at(&path, &minimal(), &backups, BACKUP_KEEP, NOON + day * DAY)
                .unwrap();
        }
        let dailies: Vec<String> = names(&backups)
            .into_iter()
            .filter(|n| n.contains(".daily-"))
            .collect();
        assert_eq!(dailies.len(), DAILY_KEEP_DAYS as usize, "{dailies:?}");
        assert_eq!(
            dailies.first().map(String::as_str),
            Some("home.daily-20261206.ron")
        );
    }

    #[test]
    fn cap_removes_oldest_first_but_keeps_newest_per_house() {
        let d = tempdir("cap");
        let backups = d.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        let mib = vec![b'x'; 1 << 20];
        for i in 0..30u64 {
            for stem in ["a", "b"] {
                std::fs::write(
                    backups.join(format!("{stem}.{:016}-000.ron", 1_000 + i)),
                    &mib,
                )
                .unwrap();
            }
        }
        let removed = enforce_cap(&backups, 50 << 20).unwrap();
        assert_eq!(removed, 10 << 20);
        let left = names(&backups);
        assert_eq!(left.len(), 50);
        assert!(left.contains(&format!("a.{:016}-000.ron", 1_029)));
        assert!(left.contains(&format!("b.{:016}-000.ron", 1_029)));
        assert!(
            !left.contains(&format!("a.{:016}-000.ron", 1_004)),
            "oldest go first"
        );
        // a single huge newest backup per house is never removed
        let d = tempdir("cap-newest");
        let backups = d.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("a.0000000000001000-000.ron"), &mib).unwrap();
        enforce_cap(&backups, 1).unwrap();
        assert_eq!(names(&backups).len(), 1);
    }

    #[test]
    fn list_is_newest_first_with_kinds() {
        let d = tempdir("list");
        let (path, backups) = (d.join("home.ron"), d.join("backups"));
        save(&path, &minimal()).unwrap();
        save_with_backup_at(&path, &minimal(), &backups, BACKUP_KEEP, NOON).unwrap();
        std::fs::write(backups.join("other.0000000000000001-000.ron"), "x").unwrap();
        std::fs::write(
            backups.join(format!("home.migrate-{:016}.ron", NOON * 1000 - 5)),
            "x",
        )
        .unwrap();
        let l = list_backups(&path, &backups).unwrap();
        assert!(l.iter().all(|b| b.name.starts_with("home.")), "{l:?}");
        assert!(l.windows(2).all(|w| w[0].unix_ms >= w[1].unix_ms), "{l:?}");
        let kinds: Vec<BackupKind> = l.iter().map(|b| b.kind).collect();
        assert!(
            kinds.contains(&BackupKind::Rolling)
                && kinds.contains(&BackupKind::Daily)
                && kinds.contains(&BackupKind::Migration)
        );
    }

    #[test]
    fn restore_backs_up_current_first() {
        let d = tempdir("restore");
        let (path, backups) = (d.join("home.ron"), d.join("backups"));
        let mut old = minimal();
        old.name = "Old".into();
        save(&path, &old).unwrap();
        let mut new = minimal();
        new.name = "New".into();
        let b = save_with_backup_at(&path, &new, &backups, BACKUP_KEEP, NOON)
            .unwrap()
            .unwrap();
        let name = b.file_name().unwrap().to_string_lossy().into_owned();
        let before = names(&backups).len();
        let h = restore_backup(&path, &backups, &name, NOON + 10).unwrap();
        assert_eq!(h.name, "Old");
        assert_eq!(load(&path).unwrap().name, "Old");
        assert_eq!(
            names(&backups).len(),
            before + 1,
            "the current version was backed up"
        );
    }

    #[test]
    fn restore_refuses_foreign_or_path_names() {
        let d = tempdir("restore-bad");
        let (path, backups) = (d.join("home.ron"), d.join("backups"));
        save(&path, &minimal()).unwrap();
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("other.0000000000000001-000.ron"), "x").unwrap();
        for bad in [
            "../home.ron",
            "other.0000000000000001-000.ron",
            "home.x/../../y.ron",
            "missing.ron",
        ] {
            assert!(restore_backup(&path, &backups, bad, NOON).is_err(), "{bad}");
        }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(ymd(0), (1970, 1, 1));
        assert_eq!(ymd(951_782_400), (2000, 2, 29));
        assert_eq!(ymd(NOON), (2026, 11, 30));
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
        // the 20 rolling ones (the day's first save also left a daily one, P6.1.3)
        let list: Vec<PathBuf> = backups_of(&backups)
            .into_iter()
            .filter(|p| !p.to_string_lossy().contains(".daily-"))
            .collect();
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
        // a schema-1 file (1.0–1.2) is backed up before it migrates to schema 2 (ADR 0067)
        let old = include_str!("../tests/fixtures/minimal.1.0.2.ron");
        std::fs::write(&path, old).unwrap();
        let h = load_with_backup(&path, &backups).unwrap();
        assert_eq!(h.schema, SCHEMA_VERSION);
        let taken = backups_of(&backups);
        assert_eq!(taken.len(), 1);
        assert_eq!(std::fs::read_to_string(&taken[0]).unwrap(), old);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            old,
            "load never writes"
        );
        // pretend this build reads schema 3: a schema-2 file is backed up before the
        // migration runs (which fails here: no 2 → 3 migration exists yet)
        save(&path, &minimal()).unwrap();
        let r = load_with_backup_at(&path, &backups, SCHEMA_VERSION + 1);
        assert!(r.is_err());
        assert_eq!(backups_of(&backups).len(), 2);
    }

    #[test]
    fn load_missing_file_is_io_error_with_path() {
        let path = tempdir("missing").join("nope.ron");
        assert!(matches!(load(&path), Err(HouseError::Io(ref m)) if m.contains("nope.ron")));
    }
}
