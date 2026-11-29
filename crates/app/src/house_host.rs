//! The core host owns the house file (plan D2): it loads it, checks revisions, validates
//! and saves with backups for every role. Clients get the document through the protocol
//! and save with `SaveHouse { base_revision, doc }`.

use std::path::{Path, PathBuf};

use floorlight_house::House;
use floorlight_house::io::{BACKUP_KEEP, load_with_backup, save_with_backup};
use floorlight_house::model::{from_ron_str, to_ron_string};
use floorlight_protocol::SaveOutcome;

/// The house file on the core host.
pub struct HouseHost {
    path: PathBuf,
    backups: PathBuf,
    /// Starts at 1 and counts saves; in memory only (a restart starts at 1 again, and
    /// every client reloads with its new session anyway).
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

    /// A host for a house that is not on disk yet (an import, a new house).
    pub fn with_house(path: &Path, backups: &Path, house: House) -> Self {
        Self {
            path: path.to_path_buf(),
            backups: backups.to_path_buf(),
            rev: 1,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-househost-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn minimal() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/houses/minimal.ron"
        ))
        .unwrap()
    }

    #[test]
    fn revisions_count_saves_and_conflict_when_stale() {
        let d = dir("rev");
        let path = d.join("home.ron");
        std::fs::write(&path, minimal()).unwrap();
        let mut h = HouseHost::open(&path, &d.join("backups")).unwrap();
        assert_eq!(h.rev(), 1);
        let doc = h.doc().to_string();
        assert_eq!(h.save(1, &doc), SaveOutcome::Saved { rev: 2 });
        assert_eq!(h.save(1, &doc), SaveOutcome::Conflict { current: 2 });
        assert!(
            std::fs::read_dir(d.join("backups")).unwrap().count() >= 1,
            "the previous version is backed up"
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
        assert!(matches!(
            h.save(1, "(not a house"),
            SaveOutcome::Invalid { .. }
        ));
        assert_eq!(h.rev(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&d);
    }
}
