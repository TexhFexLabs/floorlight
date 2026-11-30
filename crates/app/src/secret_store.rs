//! Where HA secrets live (P6.2.2, decision D8): `credentials.toml` (0600) by default, or
//! the system keyring when this device asks for it (`[device] keyring = true`) and the
//! build has the `keyring` feature. The file then keeps `store = "keyring"` and no secret.
//! An unavailable keyring (kiosk without a session, Linux today) falls back to the file
//! with one warning.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// The keyring's service name.
pub const SERVICE: &str = "floorlight";
/// Keys of the stored secrets.
pub const HA_TOKEN: &str = "ha_token";
pub const HA_REFRESH: &str = "ha_refresh_token";

/// A place for secrets.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// In memory (tests).
#[derive(Default)]
pub struct MemoryStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(key);
        Ok(())
    }
}

/// The macOS Keychain through `keyring-core`.
#[cfg(all(feature = "keyring", target_os = "macos"))]
pub struct KeyringStore;

#[cfg(all(feature = "keyring", target_os = "macos"))]
impl KeyringStore {
    /// Sets the Keychain as `keyring-core`'s store once and checks it with a probe entry.
    fn open() -> Result<Self, String> {
        let store =
            apple_native_keyring_store::keychain::Store::new().map_err(|e| e.to_string())?;
        keyring_core::set_default_store(store);
        let s = Self;
        s.set("probe", "1")?;
        s.delete("probe")?;
        Ok(s)
    }
}

#[cfg(all(feature = "keyring", target_os = "macos"))]
impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let e = keyring_core::Entry::new(SERVICE, key).map_err(|e| e.to_string())?;
        match e.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        keyring_core::Entry::new(SERVICE, key)
            .and_then(|e| e.set_password(value))
            .map_err(|e| e.to_string())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        let e = keyring_core::Entry::new(SERVICE, key).map_err(|e| e.to_string())?;
        match e.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

static PREFER: AtomicBool = AtomicBool::new(false);

/// This device wants its secrets in the keyring (`[device] keyring`), set at start and by
/// the settings.
pub fn set_prefer_keyring(on: bool) {
    PREFER.store(on, Ordering::Relaxed);
}

/// Whether this build can use a system keyring at all (the settings show the switch).
pub const KEYRING_BUILT: bool = cfg!(all(feature = "keyring", target_os = "macos"));

/// The keyring, if wanted and usable; opened (and probed) once.
pub fn keyring() -> Option<&'static dyn SecretStore> {
    if !PREFER.load(Ordering::Relaxed) {
        return None;
    }
    open_keyring()
}

/// The keyring regardless of the preference (reading a file that points to it).
pub fn open_keyring() -> Option<&'static dyn SecretStore> {
    #[cfg(all(feature = "keyring", target_os = "macos"))]
    {
        static STORE: OnceLock<Option<KeyringStore>> = OnceLock::new();
        let s = STORE.get_or_init(|| match KeyringStore::open() {
            Ok(s) => Some(s),
            Err(e) => {
                tracing::warn!(error = %e, "the system keyring is unavailable; using credentials.toml");
                None
            }
        });
        s.as_ref().map(|s| s as &dyn SecretStore)
    }
    #[cfg(not(all(feature = "keyring", target_os = "macos")))]
    {
        static WARNED: OnceLock<()> = OnceLock::new();
        WARNED.get_or_init(|| {
            tracing::warn!("this build has no system keyring; using credentials.toml");
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let m = MemoryStore::default();
        assert_eq!(m.get("k"), Ok(None));
        m.set("k", "v").unwrap();
        assert_eq!(m.get("k"), Ok(Some("v".into())));
        m.delete("k").unwrap();
        assert_eq!(m.get("k"), Ok(None));
    }

    #[test]
    fn no_keyring_unless_asked() {
        set_prefer_keyring(false);
        assert!(keyring().is_none());
    }

    /// Run by hand on a Mac: `cargo test -p floorlight-app --features keyring -- --ignored keyring_smoke`.
    #[cfg(all(feature = "keyring", target_os = "macos"))]
    #[test]
    #[ignore = "touches the real Keychain"]
    fn keyring_smoke() {
        let s = KeyringStore::open().expect("keychain");
        s.set("smoke", "value").unwrap();
        assert_eq!(s.get("smoke").unwrap().as_deref(), Some("value"));
        s.delete("smoke").unwrap();
        assert_eq!(s.get("smoke").unwrap(), None);
    }
}
