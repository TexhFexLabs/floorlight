//! The core host owns the house file (plan D2): it loads it, checks revisions, validates
//! and saves with backups for every role. Clients get the document through the protocol
//! and save with `SaveHouse { base_revision, doc }`.

use std::path::{Path, PathBuf};

use floorlight_house::House;
use floorlight_house::io::{
    BACKUP_KEEP, list_backups, load_with_backup, restore_backup, save_with_backup,
};
use floorlight_house::model::{from_ron_str, to_ron_string};
use floorlight_protocol::SaveOutcome;

/// The first revision of a run: the wall clock in milliseconds, and (within one process)
/// at least a million above the previous host's start, so it is always above any
/// revision handed out earlier in this process. A later run starts above the earlier
/// run's revisions unless the clock went back or more than one save per millisecond
/// happened over the whole run.
/// The house of a fresh install: one empty floor (the editor adds walls and rooms).
const STARTER_HOUSE: &str = r#"House(
    schema: 1,
    name: "Home",
    north_deg: 0.0,
    units: Metric,
    floors: [
        Floor(
            id: "eg",
            name: "Ground floor",
            elevation: 0.0,
            height: 2.6,
            nodes: {},
            walls: [],
            rooms: [],
        ),
    ],
)"#;

fn first_rev() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::hub_cli::unix_ms().max(1);
    let prev = LAST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |l| {
            Some(now.max(l.saturating_add(1_000_000)))
        })
        .unwrap_or(0);
    now.max(prev.saturating_add(1_000_000))
}

/// The house file on the core host.
pub struct HouseHost {
    path: PathBuf,
    backups: PathBuf,
    /// Counts saves from a start value unique to this run ([`first_rev`]), so a client
    /// that still holds a revision from before a restart always reloads (review I2).
    rev: u64,
    doc: String,
    house: House,
}

impl HouseHost {
    /// Loads (and, if needed, migrates with a backup) the house at `path`.
    pub fn open(path: &Path, backups: &Path) -> Result<Self, String> {
        let house = load_with_backup(path, backups)
            .map_err(|e| format!("cannot load house {}: {e}", path.display()))?;
        Ok(Self::with_house(path, backups, house))
    }

    /// [`HouseHost::open`], or on the very first start (no file at `path` yet) a new house
    /// with one empty floor, written on the first save. A fresh install then starts
    /// instead of failing on the missing `home.ron`.
    pub fn open_or_new(path: &Path, backups: &Path) -> Result<Self, String> {
        if path.exists() {
            return Self::open(path, backups);
        }
        tracing::info!(path = %path.display(), "no house yet; starting with an empty one");
        let house = floorlight_house::model::from_ron_str(STARTER_HOUSE)
            .map_err(|e| format!("the starter house is invalid: {e}"))?;
        Ok(Self::with_house(path, backups, house))
    }

    /// A host for a house that is not on disk yet (an import, a new house).
    pub fn with_house(path: &Path, backups: &Path, house: House) -> Self {
        Self {
            path: path.to_path_buf(),
            backups: backups.to_path_buf(),
            rev: first_rev(),
            doc: to_ron_string(&house),
            house,
        }
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// The current document as RON.
    pub fn doc(&self) -> &str {
        &self.doc
    }

    pub fn house(&self) -> &House {
        &self.house
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where this house's backups go.
    pub fn backups_dir(&self) -> &Path {
        &self.backups
    }

    /// The house is on disk (not a fresh starter house or an unsaved import).
    pub fn on_disk(&self) -> bool {
        self.path.exists()
    }

    /// Lifts the revision above `rev`, so a house that replaces another one (P7.6.3) is
    /// always a new revision for every client, whatever the old one counted to.
    pub fn bump_above(&mut self, rev: u64) {
        self.rev = self.rev.max(rev.saturating_add(1));
    }

    /// The house's backups, newest first (P6.1.3).
    pub fn backups(&self) -> Vec<floorlight_protocol::BackupEntry> {
        use floorlight_house::io::BackupKind as K;
        use floorlight_protocol::BackupKind;
        list_backups(&self.path, &self.backups)
            .unwrap_or_default()
            .into_iter()
            .map(|b| floorlight_protocol::BackupEntry {
                name: b.name.into(),
                unix_ms: b.unix_ms,
                kind: match b.kind {
                    K::Rolling => BackupKind::Rolling,
                    K::Daily => BackupKind::Daily,
                    K::Migration => BackupKind::Migration,
                },
                bytes: b.bytes,
            })
            .collect()
    }

    /// Restores backup `name` (the current file is backed up first) as a new revision.
    pub fn restore(&mut self, name: &str) -> Result<u64, String> {
        let now_s = crate::hub_cli::unix_ms() / 1000;
        let house =
            restore_backup(&self.path, &self.backups, name, now_s).map_err(|e| e.to_string())?;
        self.rev += 1;
        self.doc = to_ron_string(&house);
        self.house = house;
        tracing::info!(backup = %name, rev = self.rev, "house restored");
        Ok(self.rev)
    }

    /// Saves `doc` if it is based on the current revision and is a valid house.
    pub fn save(&mut self, base: u64, doc: &str) -> SaveOutcome {
        if base != self.rev {
            return SaveOutcome::Conflict { current: self.rev };
        }
        let house = match from_ron_str(doc) {
            Ok(h) => h,
            Err(e) => {
                return SaveOutcome::Invalid {
                    message: e.to_string().into(),
                };
            }
        };
        // a fresh install has no houses folder yet
        if let Some(dir) = self.path.parent()
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            tracing::error!(error = %e, "cannot create the houses folder");
            return SaveOutcome::Failed {
                message: e.to_string().into(),
            };
        }
        if let Err(e) = save_with_backup(&self.path, &house, &self.backups, BACKUP_KEEP) {
            tracing::error!(error = %e, "saving the house failed");
            return SaveOutcome::Failed {
                message: e.to_string().into(),
            };
        }
        self.rev += 1;
        self.doc = to_ron_string(&house);
        self.house = house;
        tracing::info!(path = %self.path.display(), rev = self.rev, "house saved");
        SaveOutcome::Saved { rev: self.rev }
    }
}

/// The file stems of the house files (`*.ron`) in `dir`, sorted (P7.6.3). A missing
/// folder has none.
pub fn house_stems(dir: &Path) -> Vec<Box<str>> {
    let mut v: Vec<Box<str>> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "ron"))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(Into::into))
        .collect();
    v.sort();
    v
}

/// `path`'s file stem if it is a house file directly in `dir`.
pub fn stem_in(path: &Path, dir: &Path) -> Option<Box<str>> {
    let parent = path.parent()?;
    let same = parent == dir
        || matches!(
            (parent.canonicalize(), dir.canonicalize()),
            (Ok(a), Ok(b)) if a == b
        );
    (same && path.extension().is_some_and(|e| e == "ron"))
        .then(|| path.file_stem()?.to_str().map(Into::into))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-househost-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A fresh install has no house file: the host starts with an empty floor, and the
    /// first save writes it.
    #[test]
    fn first_start_without_a_house_gets_an_empty_one() {
        let d = dir("first");
        let path = d.join("houses").join("home.ron");
        let mut h = HouseHost::open_or_new(&path, &d.join("backups")).unwrap();
        assert_eq!(h.house().floors.len(), 1);
        assert!(h.house().floors[0].walls.is_empty());
        floorlight_house::build_geometry(h.house()).unwrap();
        assert!(!path.exists(), "nothing written before a save");
        let doc = h.doc().to_owned();
        assert!(matches!(h.save(h.rev(), &doc), SaveOutcome::Saved { .. }));
        assert!(path.exists());
        // the next start reads the saved file
        assert_eq!(
            HouseHost::open_or_new(&path, &d.join("backups"))
                .unwrap()
                .house(),
            h.house()
        );
    }

    fn minimal() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/houses/minimal.ron"
        ))
        .unwrap()
    }

    /// Phase 6 plan, Task 6.1.3: a restore is a new revision with the backup's house.
    #[test]
    fn house_host_restore_bumps_rev() {
        let d = dir("restore");
        let path = d.join("home.ron");
        std::fs::write(&path, minimal()).unwrap();
        let mut h = HouseHost::open(&path, &d.join("backups")).unwrap();
        let rev = h.rev();
        let changed = minimal().replace("\"Minimal\"", "\"Changed\"");
        assert!(matches!(h.save(rev, &changed), SaveOutcome::Saved { .. }));
        let list = h.backups();
        let rolling = list
            .iter()
            .find(|b| b.kind == floorlight_protocol::BackupKind::Rolling)
            .expect("a rolling backup");
        let before = h.rev();
        let new_rev = h.restore(&rolling.name).unwrap();
        assert_eq!(new_rev, before + 1);
        assert_eq!(h.house().name, "Minimal");
        assert!(h.restore("../etc/passwd").is_err());
    }

    /// P7.6.3: the picker lists `*.ron` files by stem and knows which one is served.
    #[test]
    fn house_stems_lists_ron_files_sorted() {
        let d = dir("stems");
        for f in ["home.ron", "flat.ron", "notes.txt"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::fs::create_dir_all(d.join("sub.ron")).unwrap();
        assert_eq!(
            house_stems(&d),
            vec!["flat".into(), "home".into()] as Vec<Box<str>>
        );
        assert!(house_stems(&d.join("missing")).is_empty());
        assert_eq!(stem_in(&d.join("flat.ron"), &d).as_deref(), Some("flat"));
        assert_eq!(stem_in(&d.join("x").join("flat.ron"), &d), None);
        assert_eq!(stem_in(&d.join("notes.txt"), &d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn revisions_count_saves_and_conflict_when_stale() {
        let d = dir("rev");
        let path = d.join("home.ron");
        std::fs::write(&path, minimal()).unwrap();
        let mut h = HouseHost::open(&path, &d.join("backups")).unwrap();
        let r = h.rev();
        let doc = h.doc().to_string();
        assert_eq!(h.save(r, &doc), SaveOutcome::Saved { rev: r + 1 });
        assert_eq!(h.save(r, &doc), SaveOutcome::Conflict { current: r + 1 });
        assert!(
            std::fs::read_dir(d.join("backups")).unwrap().count() >= 1,
            "the previous version is backed up"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review I2: a restarted hub never reuses a revision a client may still hold, so a
    /// client reloads the (possibly replaced) file and its stale save conflicts.
    #[test]
    fn revisions_are_unique_across_restarts() {
        let d = dir("restart");
        let path = d.join("home.ron");
        std::fs::write(&path, minimal()).unwrap();
        let mut first = HouseHost::open(&path, &d.join("backups")).unwrap();
        let r1 = first.rev();
        let doc = first.doc().to_string();
        assert_eq!(first.save(r1, &doc), SaveOutcome::Saved { rev: r1 + 1 });
        drop(first);
        let mut second = HouseHost::open(&path, &d.join("backups")).unwrap();
        assert!(
            second.rev() > r1 + 1,
            "a new run starts above every old revision"
        );
        assert_eq!(
            second.save(r1 + 1, &doc),
            SaveOutcome::Conflict {
                current: second.rev()
            }
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn invalid_doc_is_refused_and_the_file_is_unchanged() {
        let d = dir("invalid");
        let path = d.join("home.ron");
        std::fs::write(&path, minimal()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut h = HouseHost::open(&path, &d.join("backups")).unwrap();
        let r = h.rev();
        assert!(matches!(
            h.save(r, "(not a house"),
            SaveOutcome::Invalid { .. }
        ));
        assert_eq!(h.rev(), r);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&d);
    }
}
