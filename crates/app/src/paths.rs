//! Where floorlight keeps its files (SPEC §10.2): XDG paths via `etcetera`.

use std::path::{Path, PathBuf};

use etcetera::AppStrategy;

const APP: &str = "floorlight";

/// All directories floorlight reads or writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `~/.config/floorlight/`: `config.toml`, `credentials.toml`.
    pub config_dir: PathBuf,
    /// `~/.config/floorlight/houses/`: `*.ron`.
    pub houses_dir: PathBuf,
    /// `~/.cache/floorlight/`.
    pub cache_dir: PathBuf,
    /// `~/.local/share/floorlight/backups/`.
    pub backups_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum PathsError {
    #[error("cannot determine the home directory: {0}")]
    NoHome(String),
}

impl Paths {
    /// Resolves the platform paths (XDG on Linux and macOS, via `etcetera`).
    pub fn resolve() -> Result<Self, PathsError> {
        let strategy = etcetera::choose_app_strategy(etcetera::AppStrategyArgs {
            top_level_domain: "io.github".into(),
            author: "TexhFexLabs".into(),
            app_name: APP.into(),
        })
        .map_err(|e| PathsError::NoHome(e.to_string()))?;
        let config_dir = strategy.config_dir();
        Ok(Self {
            houses_dir: config_dir.join("houses"),
            config_dir,
            cache_dir: strategy.cache_dir(),
            backups_dir: strategy.data_dir().join("backups"),
        })
    }

    /// The same layout below `root` (`config/`, `cache/`, `data/`), for tests and portable
    /// setups.
    pub fn with_root(root: &Path) -> Self {
        let config_dir = root.join("config").join(APP);
        Self {
            houses_dir: config_dir.join("houses"),
            config_dir,
            cache_dir: root.join("cache").join(APP),
            backups_dir: root.join("data").join(APP).join("backups"),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn credentials_file(&self) -> PathBuf {
        self.config_dir.join("credentials.toml")
    }

    /// `~/.config/floorlight/hub.toml`: hub-wide settings on the core host (P3.1.5).
    pub fn hub_config_file(&self) -> PathBuf {
        self.config_dir.join("hub.toml")
    }

    /// `~/.config/floorlight/hub/`: the hub's devices, certificate and CLI secret (0600).
    pub fn hub_dir(&self) -> PathBuf {
        self.config_dir.join("hub")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_root_layout() {
        let p = Paths::with_root(Path::new("/r"));
        assert_eq!(p.config_dir, Path::new("/r/config/floorlight"));
        assert_eq!(p.houses_dir, Path::new("/r/config/floorlight/houses"));
        assert_eq!(p.cache_dir, Path::new("/r/cache/floorlight"));
        assert_eq!(p.backups_dir, Path::new("/r/data/floorlight/backups"));
        assert_eq!(
            p.config_file(),
            Path::new("/r/config/floorlight/config.toml")
        );
        assert_eq!(
            p.credentials_file(),
            Path::new("/r/config/floorlight/credentials.toml")
        );
        assert_eq!(p.hub_dir(), Path::new("/r/config/floorlight/hub"));
    }

    #[test]
    fn resolve_uses_app_name() {
        let p = Paths::resolve().unwrap();
        for dir in [&p.config_dir, &p.cache_dir] {
            assert!(dir.ends_with("floorlight"), "{}", dir.display());
        }
        assert!(p.houses_dir.starts_with(&p.config_dir));
        assert!(p.backups_dir.ends_with("floorlight/backups"));
    }
}
