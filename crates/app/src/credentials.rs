//! `credentials.toml`: the HA token, readable by the owner only (mode 0600).

use std::path::{Path, PathBuf};

use floorlight_ha::Token;
use serde::Deserialize;

/// Secrets loaded from `credentials.toml`.
#[derive(Debug, Clone)]
pub struct Credentials {
    /// A long-lived token, or the last access token of a login (P6.2.1).
    pub ha_token: Token,
    /// The login's refresh token: the access token is renewed with it (P6.2.1).
    pub ha_refresh: Option<Token>,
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
    #[serde(default)]
    token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    /// `"keyring"`: the secrets are in the system keyring (P6.2.2).
    #[serde(default)]
    store: Option<String>,
}

/// Loads `credentials.toml`. On Unix, refuses files that group or others can access.
///
/// ```toml
/// [home_assistant]
/// token = "<long-lived access token>"
/// ```
pub fn load_credentials(path: &Path) -> Result<Credentials, CredentialsError> {
    load_credentials_from(path, crate::secret_store::open_keyring)
}

/// [`load_credentials`] with the keyring to use when the file points to one (tests pass a
/// memory store).
pub fn load_credentials_from(
    path: &Path,
    keyring: impl FnOnce() -> Option<&'static dyn crate::secret_store::SecretStore>,
) -> Result<Credentials, CredentialsError> {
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
    let mut ha = file.home_assistant;
    if ha.store.as_deref() == Some("keyring") {
        use crate::secret_store::{HA_REFRESH, HA_TOKEN};
        let store = keyring().ok_or_else(|| {
            CredentialsError::Parse(
                "the HA token is in the system keyring, which is unavailable".into(),
            )
        })?;
        let get = |k| store.get(k).map_err(CredentialsError::Parse);
        ha.token = get(HA_TOKEN)?.unwrap_or_default();
        ha.refresh_token = get(HA_REFRESH)?;
    }
    if ha.token.is_empty() && ha.refresh_token.is_none() {
        return Err(CredentialsError::Parse(
            "[home_assistant] needs a token".into(),
        ));
    }
    Ok(Credentials {
        ha_token: Token::new(&ha.token),
        ha_refresh: ha
            .refresh_token
            .filter(|r| !r.is_empty())
            .map(|r| Token::new(&r)),
    })
}

/// Stores the HA token in `credentials.toml` (mode 0600), keeping the file's other
/// sections. Refuses an existing file that others can read (as [`load_credentials`]).
pub fn save_ha_token(path: &Path, token: &str) -> Result<(), CredentialsError> {
    save_ha(path, token, None)
}

/// Stores a login's tokens (P6.2.1): the access token and the refresh token.
pub fn save_ha_login(path: &Path, access: &str, refresh: &str) -> Result<(), CredentialsError> {
    save_ha(path, access, Some(refresh))
}

/// `refresh`: `Some` stores it, `None` removes a stored one (a long-lived token replaces a
/// login).
fn save_ha(path: &Path, token: &str, refresh: Option<&str>) -> Result<(), CredentialsError> {
    save_ha_to(path, token, refresh, crate::secret_store::keyring())
}

/// Stores the HA secrets in `keyring` (the file gets `store = "keyring"`), or in the file
/// when `keyring` is `None` or fails (with a warning).
pub fn save_ha_to(
    path: &Path,
    token: &str,
    refresh: Option<&str>,
    keyring: Option<&dyn crate::secret_store::SecretStore>,
) -> Result<(), CredentialsError> {
    use crate::secret_store::{HA_REFRESH, HA_TOKEN};
    let in_keyring = keyring.is_some_and(|k| {
        let r = k.set(HA_TOKEN, token).and_then(|()| match refresh {
            Some(r) => k.set(HA_REFRESH, r),
            None => k.delete(HA_REFRESH),
        });
        if let Err(e) = &r {
            tracing::warn!(error = %e, "cannot store the HA token in the keyring; using credentials.toml");
        }
        r.is_ok()
    });
    let (token, refresh) = if in_keyring {
        ("", None)
    } else {
        (token, refresh)
    };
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
        match refresh {
            Some(r) => {
                t.insert("refresh_token".into(), toml::Value::String(r.into()));
            }
            None => {
                t.remove("refresh_token");
            }
        }
        if in_keyring {
            t.insert("store".into(), toml::Value::String("keyring".into()));
        } else {
            t.remove("store");
        }
    }
    let text = toml::to_string(&table).map_err(|e| CredentialsError::Parse(e.to_string()))?;
    floorlight_hub::store::write_private(path, text.as_bytes()).map_err(io)
}

/// `credentials.toml` with the secrets in the file, for a bundle (phase 6 review I4): a
/// file that points to the keyring gets the token and refresh token from it and loses the
/// `store` marker, so the bundle works on another machine.
pub fn portable_credentials(path: &Path) -> Result<Vec<u8>, CredentialsError> {
    portable_credentials_from(path, crate::secret_store::open_keyring)
}

/// [`portable_credentials`] with the keyring to read (tests pass a memory store).
pub fn portable_credentials_from(
    path: &Path,
    keyring: impl FnOnce() -> Option<&'static dyn crate::secret_store::SecretStore>,
) -> Result<Vec<u8>, CredentialsError> {
    let c = load_credentials_from(path, keyring)?;
    let text = std::fs::read_to_string(path).map_err(|e| CredentialsError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let mut table = text
        .parse::<toml::Table>()
        .map_err(|e| CredentialsError::Parse(e.to_string()))?;
    if let Some(t) = table
        .get_mut("home_assistant")
        .and_then(toml::Value::as_table_mut)
        && t.remove("store").is_some()
    {
        t.insert("token".into(), c.ha_token.expose().into());
        if let Some(r) = &c.ha_refresh {
            t.insert("refresh_token".into(), r.expose().into());
        }
    }
    toml::to_string(&table)
        .map(String::into_bytes)
        .map_err(|e| CredentialsError::Parse(e.to_string()))
}

/// Moves the stored HA secrets into `keyring` (or back into the file with `None`), for the
/// settings' keyring switch (P6.2.2).
pub fn relocate_ha_secrets(
    path: &Path,
    keyring: Option<&dyn crate::secret_store::SecretStore>,
) -> Result<(), CredentialsError> {
    let c = match load_credentials(path) {
        Ok(c) => c,
        Err(CredentialsError::Missing(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    save_ha_to(
        path,
        c.ha_token.expose(),
        c.ha_refresh.as_ref().map(Token::expose),
        keyring,
    )?;
    if keyring.is_none()
        && let Some(k) = crate::secret_store::open_keyring()
    {
        let _ = k.delete(crate::secret_store::HA_TOKEN);
        let _ = k.delete(crate::secret_store::HA_REFRESH);
    }
    Ok(())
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
    let fingerprint = floorlight_hub::pairing::parse_fingerprint(fp)
        .ok_or_else(|| CredentialsError::Parse("[hub] fingerprint is not a SHA-256".into()))?;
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

    /// Phase 6 plan, Task 6.2.2: secrets go to the keyring and the file only points there.
    #[test]
    fn credentials_round_trip_through_a_store() {
        use crate::secret_store::{MemoryStore, SecretStore};
        static MEM: std::sync::LazyLock<MemoryStore> =
            std::sync::LazyLock::new(MemoryStore::default);
        let dir = std::env::temp_dir().join(format!("fl-cred-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("credentials.toml");
        save_ha_to(&p, "acc-placeholder", Some("ref-placeholder"), Some(&*MEM)).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("store = \"keyring\""), "{text}");
        assert!(
            !text.contains("placeholder"),
            "no secret in the file: {text}"
        );
        let c = load_credentials_from(&p, || Some(&*MEM as &dyn SecretStore)).unwrap();
        assert_eq!(c.ha_token.expose(), "acc-placeholder");
        assert_eq!(
            c.ha_refresh.as_ref().map(Token::expose),
            Some("ref-placeholder")
        );
        // the keyring went away: a clear error, not an empty token
        assert!(load_credentials_from(&p, || None).is_err());
    }

    /// Phase 6 review I4: a bundle carries the secrets, not the keyring marker.
    #[test]
    fn portable_credentials_inline_the_keyring_secrets() {
        use crate::secret_store::{MemoryStore, SecretStore};
        static MEM: std::sync::LazyLock<MemoryStore> =
            std::sync::LazyLock::new(MemoryStore::default);
        let dir = std::env::temp_dir().join(format!("fl-cred-port-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("credentials.toml");
        save_ha_to(&p, "acc-placeholder", Some("ref-placeholder"), Some(&*MEM)).unwrap();
        let out = portable_credentials_from(&p, || Some(&*MEM as &dyn SecretStore)).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("store"), "{text}");
        let q = dir.join("copy.toml");
        floorlight_hub::store::write_private(&q, text.as_bytes()).unwrap();
        let c = load_credentials_from(&q, || None).unwrap();
        assert_eq!(c.ha_token.expose(), "acc-placeholder");
        assert_eq!(
            c.ha_refresh.as_ref().map(Token::expose),
            Some("ref-placeholder")
        );
    }

    /// A failing keyring leaves the secret in the 0600 file.
    #[test]
    fn keyring_failure_falls_back_to_file() {
        use crate::secret_store::SecretStore;
        struct Broken;
        impl SecretStore for Broken {
            fn get(&self, _: &str) -> Result<Option<String>, String> {
                Err("locked".into())
            }
            fn set(&self, _: &str, _: &str) -> Result<(), String> {
                Err("locked".into())
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                Err("locked".into())
            }
        }
        let dir = std::env::temp_dir().join(format!("fl-cred-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("credentials.toml");
        save_ha_to(&p, "tok-placeholder", None, Some(&Broken)).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.contains("store"), "{text}");
        assert_eq!(
            load_credentials(&p).unwrap().ha_token.expose(),
            "tok-placeholder"
        );
    }

    /// Phase 6 plan, Task 6.2.1: a login stores access and refresh token; a long-lived
    /// token replaces the login again.
    #[test]
    fn login_tokens_round_trip() {
        let dir = std::env::temp_dir().join(format!("fl-cred-login-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("credentials.toml");
        save_ha_login(&p, "acc-placeholder", "ref-placeholder").unwrap();
        let c = load_credentials(&p).unwrap();
        assert_eq!(c.ha_token.expose(), "acc-placeholder");
        assert_eq!(
            c.ha_refresh.as_ref().map(Token::expose),
            Some("ref-placeholder")
        );
        save_ha_token(&p, "long-lived").unwrap();
        let c = load_credentials(&p).unwrap();
        assert!(c.ha_refresh.is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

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
        assert_eq!(
            format!("{creds:?}"),
            "Credentials { ha_token: Token(***), ha_refresh: None }"
        );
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
