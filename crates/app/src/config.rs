//! `config.toml`: device settings edited in the app (SPEC §10.2). This phase reads and
//! writes the touch editor PIN; unknown keys are kept as they are (P6.1.1 adds the rest).

use std::path::Path;

/// Device settings; the whole file is kept as a table so unknown keys survive a save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceConfig {
    table: toml::Table,
}

/// Why `config.toml` cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path}: {message}")]
    Parse { path: String, message: String },
}

impl DeviceConfig {
    /// Reads `config.toml`; a missing file is an empty config.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        let table = text
            .parse::<toml::Table>()
            .map_err(|e| ConfigError::Parse {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
        Ok(Self { table })
    }

    /// Writes `config.toml` atomically (temp file + rename).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let io = |source| ConfigError::Io {
            path: path.display().to_string(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = toml::to_string(&self.table).map_err(|e| ConfigError::Parse {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(io)?;
        // the file holds the touch-editor PIN hash: owner only (review M2)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).map_err(io)?;
        }
        std::fs::rename(&tmp, path).map_err(io)
    }

    /// The stored touch editor PIN hash (`[touch_editor] pin`).
    pub fn touch_pin(&self) -> Option<&str> {
        self.table.get("touch_editor")?.get("pin")?.as_str()
    }

    pub fn set_touch_pin(&mut self, pin_hash: Option<&str>) {
        let section = self
            .table
            .entry("touch_editor")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let Some(t) = section.as_table_mut() {
            match pin_hash {
                Some(h) => {
                    t.insert("pin".into(), toml::Value::String(h.into()));
                }
                None => {
                    t.remove("pin");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("floorlight-config-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_is_empty() {
        let c = DeviceConfig::load(&tempdir("missing").join("config.toml")).unwrap();
        assert_eq!(c.touch_pin(), None);
    }

    #[test]
    fn config_preserves_unknown_keys() {
        let path = tempdir("keys").join("config.toml");
        std::fs::write(&path, "theme = \"dark\"\n\n[kiosk]\ndim_after = 60\n").unwrap();
        let mut c = DeviceConfig::load(&path).unwrap();
        c.set_touch_pin(Some("sha256$00$11"));
        c.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("theme = \"dark\""), "{text}");
        assert!(text.contains("dim_after = 60"));
        let back = DeviceConfig::load(&path).unwrap();
        assert_eq!(back.touch_pin(), Some("sha256$00$11"));
        let mut c = back;
        c.set_touch_pin(None);
        assert_eq!(c.touch_pin(), None);
    }

    #[test]
    fn broken_file_is_an_error() {
        let path = tempdir("broken").join("config.toml");
        std::fs::write(&path, "this is [not toml").unwrap();
        assert!(DeviceConfig::load(&path).is_err());
    }

    /// Phase 2 review M2: config.toml holds the PIN hash, so only the owner may read it.
    #[cfg(unix)]
    #[test]
    fn config_is_written_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let path = tempdir("mode").join("config.toml");
        let mut c = DeviceConfig::default();
        c.set_touch_pin(Some("sha256$00$11"));
        c.save(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }
}
