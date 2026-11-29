//! `credentials.toml`: the HA token, readable by the owner only (mode 0600).

use std::path::{Path, PathBuf};

use floorlight_ha::Token;
use serde::Deserialize;

/// Secrets loaded from `credentials.toml`.
#[derive(Debug, Clone)]
pub struct Credentials {
    pub ha_token: Token,
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialsError {
    #[error("credentials file {} not found", .0.display())]
    Missing(PathBuf),
    #[error("credentials file {} has mode {mode:o}; run `chmod 600 {}`", path.display(), path.display())]
    InsecurePermissions { path: PathBuf, mode: u32 },
    /// Never contains file content, so a token cannot leak into logs.
    #[error("credentials file is invalid: {0}")]
    Parse(String),
    #[error("cannot read credentials file {}: {msg}", path.display())]
    Io { path: PathBuf, msg: String },
}

#[derive(Deserialize)]
struct File {
    home_assistant: HomeAssistant,
}

#[derive(Deserialize)]
struct HomeAssistant {
    token: String,
}

/// Loads `credentials.toml`. On Unix, refuses files that group or others can access.
///
/// ```toml
/// [home_assistant]
/// token = "<long-lived access token>"
/// ```
pub fn load_credentials(path: &Path) -> Result<Credentials, CredentialsError> {
    let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => CredentialsError::Missing(path.to_path_buf()),
        _ => CredentialsError::Io {
            path: path.to_path_buf(),
            msg: e.to_string(),
        },
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(CredentialsError::InsecurePermissions {
                path: path.to_path_buf(),
                mode,
            });
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    let text = std::fs::read_to_string(path).map_err(|e| CredentialsError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let file: File = toml::from_str(&text).map_err(|e| {
        let line = e
            .span()
            .map(|s| text[..s.start.min(text.len())].lines().count().max(1));
        match line {
            Some(line) => CredentialsError::Parse(format!("line {line}: {}", e.message())),
            None => CredentialsError::Parse(e.message().to_string()),
        }
    })?;
    Ok(Credentials {
        ha_token: Token::new(&file.home_assistant.token),
    })
}

/// Stores the HA token in `credentials.toml` (mode 0600), keeping the file's other
/// sections. Refuses an existing file that others can read (as [`load_credentials`]).
pub fn save_ha_token(path: &Path, token: &str) -> Result<(), CredentialsError> {
    let io = |e: floorlight_hub::store::StoreError| CredentialsError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    };
    let mut table = match load_credentials(path) {
        Ok(_) | Err(CredentialsError::Parse(_)) => {
            let text = std::fs::read_to_string(path).map_err(|e| CredentialsError::Io {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
            text.parse::<toml::Table>().unwrap_or_default()
        }
        Err(CredentialsError::Missing(_)) => toml::Table::new(),
        Err(e) => return Err(e),
    };
    let ha = table
        .entry("home_assistant")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if let Some(t) = ha.as_table_mut() {
        t.insert("token".into(), toml::Value::String(token.into()));
    }
    let text = toml::to_string(&table).map_err(|e| CredentialsError::Parse(e.to_string()))?;
    floorlight_hub::store::write_private(path, text.as_bytes()).map_err(io)
}

/// The client role's pairing (`[hub]` in `credentials.toml`, P3.2.1).
#[derive(Clone, PartialEq, Eq)]
pub struct HubCredentials {
    /// `host:port` as given to `--connect`.
    pub address: String,
    pub token: String,
    /// The pinned SHA-256 of the hub certificate (ADR 0037).
    pub fingerprint: [u8; 32],
}

impl std::fmt::Debug for HubCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubCredentials")
            .field("address", &self.address)
            .field("token", &"***")
            .finish_non_exhaustive()
    }
}

fn read_table(path: &Path) -> Result<Option<toml::Table>, CredentialsError> {
    match floorlight_hub::store::check_private(path) {
        Ok(false) => return Ok(None),
        Ok(true) => {}
        Err(floorlight_hub::store::StoreError::InsecurePermissions { mode, .. }) => {
            return Err(CredentialsError::InsecurePermissions {
                path: path.to_path_buf(),
                mode,
            });
        }
        Err(e) => {
            return Err(CredentialsError::Io {
                path: path.to_path_buf(),
                msg: e.to_string(),
            });
        }
    }
    let text = std::fs::read_to_string(path).map_err(|e| CredentialsError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    text.parse::<toml::Table>()
        .map(Some)
        .map_err(|e| CredentialsError::Parse(e.message().to_string()))
}

/// The stored pairing for `address`, if any (another address means "pair again").
pub fn load_hub(path: &Path, address: &str) -> Result<Option<HubCredentials>, CredentialsError> {
    let Some(table) = read_table(path)? else {
        return Ok(None);
    };
    let Some(hub) = table.get("hub").and_then(toml::Value::as_table) else {
        return Ok(None);
    };
    let get = |k: &str| hub.get(k).and_then(toml::Value::as_str);
    let (Some(addr), Some(token), Some(fp)) = (get("address"), get("token"), get("fingerprint"))
    else {
        return Err(CredentialsError::Parse(
            "[hub] needs address, token and fingerprint".into(),
        ));
    };
    if addr != address {
        return Ok(None);
    }
    let hex: String = fp.chars().filter(char::is_ascii_hexdigit).collect();
    let mut fingerprint = [0u8; 32];
    if hex.len() != 64 {
        return Err(CredentialsError::Parse(
            "[hub] fingerprint is not a SHA-256".into(),
        ));
    }
    for (i, b) in fingerprint.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| CredentialsError::Parse("[hub] fingerprint is not hex".into()))?;
    }
    Ok(Some(HubCredentials {
        address: addr.into(),
        token: token.into(),
        fingerprint,
    }))
}

/// Stores the pairing in `[hub]` (0600), keeping the other sections.
pub fn save_hub(path: &Path, hub: &HubCredentials) -> Result<(), CredentialsError> {
    let mut table = read_table(path)?.unwrap_or_default();
    let mut t = toml::Table::new();
    t.insert("address".into(), hub.address.clone().into());
    t.insert("token".into(), hub.token.clone().into());
    t.insert(
        "fingerprint".into(),
        floorlight_hub::pairing::format_fingerprint(&hub.fingerprint).into(),
    );
    table.insert("hub".into(), toml::Value::Table(t));
    let text = toml::to_string(&table).map_err(|e| CredentialsError::Parse(e.to_string()))?;
    floorlight_hub::store::write_private(path, text.as_bytes()).map_err(|e| CredentialsError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A fresh directory under the system temp dir (no `tempfile` dependency).
    fn tempdir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("floorlight-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, body: &str, mode: u32) -> PathBuf {
        let path = dir.join("credentials.toml");
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
        path
    }

    #[cfg(unix)]
    #[test]
    fn rejects_0644() {
        let dir = tempdir("0644");
        let path = write(&dir, "[home_assistant]\ntoken = \"abc\"\n", 0o644);
        let err = load_credentials(&path).unwrap_err();
        assert!(matches!(
            err,
            CredentialsError::InsecurePermissions { mode: 0o644, .. }
        ));
        let msg = err.to_string();
        assert!(
            msg.contains("644") && msg.contains(&format!("chmod 600 {}", path.display())),
            "{msg}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_group_readable_0640() {
        let dir = tempdir("0640");
        let path = write(&dir, "[home_assistant]\ntoken = \"abc\"\n", 0o640);
        assert!(matches!(
            load_credentials(&path),
            Err(CredentialsError::InsecurePermissions { .. })
        ));
    }

    #[test]
    fn accepts_0600_and_parses_token() {
        let dir = tempdir("0600");
        let path = write(&dir, "[home_assistant]\ntoken = \"abc.def\"\n", 0o600);
        let creds = load_credentials(&path).unwrap();
        assert_eq!(creds.ha_token.expose(), "abc.def");
        assert_eq!(format!("{creds:?}"), "Credentials { ha_token: Token(***) }");
    }

    #[test]
    fn accepts_0400() {
        let dir = tempdir("0400");
        let path = write(&dir, "[home_assistant]\ntoken = \"t\"\n", 0o400);
        assert!(load_credentials(&path).is_ok());
    }

    #[test]
    fn missing_file_error_names_path() {
        let path = tempdir("missing").join("credentials.toml");
        let err = load_credentials(&path).unwrap_err();
        assert!(matches!(err, CredentialsError::Missing(ref p) if *p == path));
        assert!(err.to_string().contains(&path.display().to_string()));
    }

    #[test]
    fn parse_error_does_not_leak_token() {
        let dir = tempdir("parse");
        let path = write(
            &dir,
            "[home_assistant]\ntoken = \"super-secret\"\nbroken = \n",
            0o600,
        );
        let err = load_credentials(&path).unwrap_err();
        assert!(matches!(err, CredentialsError::Parse(_)));
        assert!(!err.to_string().contains("super-secret"), "{err}");
    }

    #[test]
    fn saving_the_token_keeps_other_sections_and_is_private() {
        let dir = tempdir("save");
        let path = write(
            &dir,
            "[home_assistant]\ntoken = \"old\"\n\n[hub]\naddress = \"x\"\n",
            0o600,
        );
        save_ha_token(&path, "new.token").unwrap();
        assert_eq!(
            load_credentials(&path).unwrap().ha_token.expose(),
            "new.token"
        );
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("address = \"x\"")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let fresh = tempdir("save-new").join("credentials.toml");
        save_ha_token(&fresh, "t").unwrap();
        assert_eq!(load_credentials(&fresh).unwrap().ha_token.expose(), "t");
    }

    #[test]
    fn hub_pairing_roundtrips_privately() {
        let path = tempdir("hub").join("credentials.toml");
        assert_eq!(load_hub(&path, "zima:7420").unwrap(), None);
        let h = HubCredentials {
            address: "zima:7420".into(),
            token: "ab".repeat(32),
            fingerprint: [0xcd; 32],
        };
        save_hub(&path, &h).unwrap();
        assert_eq!(load_hub(&path, "zima:7420").unwrap(), Some(h.clone()));
        assert_eq!(load_hub(&path, "other:7420").unwrap(), None);
        assert!(!format!("{h:?}").contains("abab"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn missing_token_is_parse_error() {
        let dir = tempdir("notoken");
        let path = write(&dir, "[home_assistant]\n", 0o600);
        assert!(matches!(
            load_credentials(&path),
            Err(CredentialsError::Parse(_))
        ));
    }
}
