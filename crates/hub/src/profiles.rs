//! `hub/device-profiles.toml`: every device's own settings layer and its admin locks
//! (phase 10, ADR 0054). Mode 0600 like `devices.toml`.
//!
//! ```toml
//! [[device]]
//! key = "browser:00112233445566778899aabbccddeeff"
//! rev = 4
//! first_user = "Kim"
//! agent = "Safari iPad"
//! last_seen_ms = 1764400000000
//! locks = ["theme_dark"]
//!
//! [device.values]
//! name = "Hall tablet"
//! theme_dark = "Neon"
//!
//! [device.houses.home]
//! location_room = "hall"
//! ```
//!
//! The admin defaults are not in this file: the core host keeps them in `hub.toml`
//! (`[device_defaults]`) and hands them over with [`ProfileStore::load_defaults`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use floorlight_protocol::{DeviceId, DeviceKey, FieldKey, Profile, ProfileView, Values};
use serde::{Deserialize, Serialize};

use crate::registry::LAST_SEEN_WRITE_MS;
use crate::store::{StoreError, check_private, write_private};

/// A write to a device's own layer that the store refused.
#[derive(Debug, thiserror::Error)]
pub enum SetError {
    /// The edit was based on an older revision than the stored one.
    #[error("the profile changed since revision {base}")]
    Conflict { base: u64 },
    /// The device tried to change a field an admin locked.
    #[error("{} is locked", .0.as_str())]
    Locked(FieldKey),
    /// A value, a house name or the number of houses is over the limits.
    #[error("the profile is too large")]
    TooLarge,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The longest value a profile field may hold (a list of hidden rooms fits easily).
pub const MAX_VALUE_BYTES: usize = 4096;
/// The most houses one device keeps per-house values for.
pub const MAX_HOUSES: usize = 16;
/// The longest device name (an admin's rename and a device's own `Name`).
pub const MAX_NAME_CHARS: usize = 64;
/// The most HA panel browsers the store keeps; anyone signed in to HA can make up a new
/// browser id, and each one is a file write (review M2).
pub const MAX_BROWSERS: usize = 256;
/// A browser unseen this long may make room for a new one when the store is full.
pub const STALE_BROWSER_MS: u64 = 90 * 86_400_000;
/// The longest stored user agent.
pub const MAX_AGENT_CHARS: usize = 200;

/// Who writes a device's own layer: the device itself is bound by the locks, an admin
/// is not (design §4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    Device,
    Admin,
}

/// One device as stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredDevice {
    /// Overrides and locks. The device name is `own.values[Name]`.
    pub own: Profile,
    pub rev: u64,
    pub first_user: Option<Box<str>>,
    pub agent: Option<Box<str>>,
    pub last_seen_ms: u64,
}

/// The device profiles plus the admin defaults (in memory).
pub struct ProfileStore {
    path: PathBuf,
    devices: BTreeMap<DeviceKey, StoredDevice>,
    defaults: Profile,
    defaults_rev: u64,
    /// Per device: when its last-seen time last reached the file.
    seen_written: BTreeMap<DeviceKey, u64>,
}

impl ProfileStore {
    /// Loads `device-profiles.toml` (refused if group or others can read it); a missing
    /// file is an empty store.
    pub fn open(path: PathBuf) -> Result<Self, StoreError> {
        let mut devices = BTreeMap::new();
        if check_private(&path)? {
            let text = std::fs::read_to_string(&path).map_err(|e| StoreError::Io {
                path: path.clone(),
                msg: e.to_string(),
            })?;
            let file: File = toml::from_str(&text).map_err(|e| StoreError::Parse {
                path: path.clone(),
                msg: e.message().to_string(),
            })?;
            for d in file.device {
                let Some(key) = parse_key(&d.key) else {
                    tracing::warn!(key = %d.key, "unknown device key in device-profiles.toml; skipped");
                    continue;
                };
                devices.insert(key, d.into_stored());
            }
        }
        let seen_written = devices.iter().map(|(k, d)| (*k, d.last_seen_ms)).collect();
        Ok(Self {
            path,
            devices,
            defaults: Profile::default(),
            defaults_rev: 0,
            seen_written,
        })
    }

    /// Sets the admin defaults read from `hub.toml` (no write, no new revision).
    pub fn load_defaults(&mut self, values: Values) {
        self.defaults = sanitize_defaults(Profile {
            values,
            ..Profile::default()
        });
    }

    /// The admin defaults (for `hub.toml`).
    pub fn defaults(&self) -> &Profile {
        &self.defaults
    }

    /// What `key` sees: its own layer (empty for an unknown device) and the defaults.
    /// `house` stays empty: the fanout knows the served house.
    pub fn view(&self, key: &DeviceKey) -> ProfileView {
        let (own, rev) = self
            .devices
            .get(key)
            .map(|d| (d.own.clone(), d.rev))
            .unwrap_or_default();
        ProfileView {
            own,
            defaults: self.defaults.clone(),
            rev,
            house: Box::default(),
        }
    }

    /// The view of a session that has no device (an HA panel browser without an id).
    pub fn anonymous_view(&self) -> ProfileView {
        ProfileView {
            defaults: self.defaults.clone(),
            ..ProfileView::default()
        }
    }

    pub fn get(&self, key: &DeviceKey) -> Option<&StoredDevice> {
        self.devices.get(key)
    }

    /// Replaces `key`'s global values and its values for `house` with `own`'s (other
    /// houses and the locks stay). Returns the new revision.
    ///
    /// # Errors
    /// [`SetError::Conflict`] when `base_rev` is not the stored revision,
    /// [`SetError::Locked`] when a [`Writer::Device`] changes a locked field, and
    /// [`SetError::Store`] when the file cannot be written (memory stays unchanged).
    pub fn set_own(
        &mut self,
        key: DeviceKey,
        house: &str,
        own: Profile,
        base_rev: u64,
        writer: Writer,
        now_ms: u64,
    ) -> Result<u64, SetError> {
        let too_long = |v: &Values| v.values().any(|x| x.len() > MAX_VALUE_BYTES);
        if house.len() > 128 || too_long(&own.values) || own.houses.get(house).is_some_and(too_long)
        {
            return Err(SetError::TooLarge);
        }
        let current = self.devices.get(&key).cloned().unwrap_or_default();
        if !current.own.houses.contains_key(house) && current.own.houses.len() >= MAX_HOUSES {
            return Err(SetError::TooLarge);
        }
        if base_rev != current.rev {
            return Err(SetError::Conflict { base: base_rev });
        }
        let mut next = current.clone();
        let (mut values, house_values) = split(own, house);
        // the same cap as an admin's rename (review N1)
        if let Some(name) = values.get(&FieldKey::Name).map(|n| capped_name(n)) {
            if name.is_empty() {
                values.remove(&FieldKey::Name);
            } else {
                values.insert(FieldKey::Name, name.into());
            }
        }
        next.own.values = values;
        if house_values.is_empty() {
            next.own.houses.remove(house);
        } else {
            next.own.houses.insert(house.into(), house_values);
        }
        if writer == Writer::Device
            && let Some(k) = current
                .own
                .locks
                .iter()
                .copied()
                .find(|&k| current.own.value(k, Some(house)) != next.own.value(k, Some(house)))
        {
            return Err(SetError::Locked(k));
        }
        next.rev = current.rev + 1;
        next.last_seen_ms = next.last_seen_ms.max(now_ms);
        Ok(self.commit(key, next)?)
    }

    /// Replaces the admin defaults (non-defaultable and per-house keys are dropped).
    /// Returns the new defaults revision; the caller writes `hub.toml`.
    pub fn set_defaults(&mut self, defaults: Profile) -> u64 {
        self.defaults = sanitize_defaults(defaults);
        self.defaults_rev += 1;
        self.defaults_rev
    }

    /// Replaces `key`'s locks (admin). Returns the new revision.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be written (memory stays unchanged).
    pub fn set_locks(
        &mut self,
        key: DeviceKey,
        locks: BTreeSet<FieldKey>,
    ) -> Result<u64, StoreError> {
        let mut next = self.devices.get(&key).cloned().unwrap_or_default();
        next.own.locks = locks;
        next.rev += 1;
        self.commit(key, next)
    }

    /// Clears `key`'s overrides: the global values except the name, and the values for
    /// `house` (other houses and the locks stay). Returns the new revision.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be written (memory stays unchanged).
    pub fn reset(&mut self, key: DeviceKey, house: &str) -> Result<u64, StoreError> {
        let mut next = self.devices.get(&key).cloned().unwrap_or_default();
        next.own.values.retain(|k, _| *k == FieldKey::Name);
        next.own.houses.remove(house);
        next.rev += 1;
        self.commit(key, next)
    }

    /// Copies `src`'s overrides onto `dst` (design §4.5): the global values without the
    /// name, and the values for `house` without the location room. `dst` keeps its name,
    /// location room, other houses and locks. Returns `dst`'s new revision.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be written (memory stays unchanged).
    pub fn copy_from(
        &mut self,
        src: &DeviceKey,
        dst: DeviceKey,
        house: &str,
    ) -> Result<u64, StoreError> {
        let from = self.devices.get(src).cloned().unwrap_or_default();
        let mut next = self.devices.get(&dst).cloned().unwrap_or_default();
        let name = next.own.values.remove(&FieldKey::Name);
        next.own.values = from.own.values;
        next.own.values.remove(&FieldKey::Name);
        if let Some(n) = name {
            next.own.values.insert(FieldKey::Name, n);
        }
        let location = next
            .own
            .houses
            .get(house)
            .and_then(|h| h.get(&FieldKey::LocationRoom).cloned());
        let mut house_values = from.own.houses.get(house).cloned().unwrap_or_default();
        house_values.remove(&FieldKey::LocationRoom);
        if let Some(l) = location {
            house_values.insert(FieldKey::LocationRoom, l);
        }
        if house_values.is_empty() {
            next.own.houses.remove(house);
        } else {
            next.own.houses.insert(house.into(), house_values);
        }
        next.rev += 1;
        self.commit(dst, next)
    }

    /// Renames `key` (an empty name removes it, so the device's default label shows).
    /// Returns the new revision.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be written (memory stays unchanged).
    pub fn rename(&mut self, key: DeviceKey, name: &str) -> Result<u64, StoreError> {
        let mut next = self.devices.get(&key).cloned().unwrap_or_default();
        let name = capped_name(name);
        if name.is_empty() {
            next.own.values.remove(&FieldKey::Name);
        } else {
            next.own.values.insert(FieldKey::Name, name.into());
        }
        next.rev += 1;
        self.commit(key, next)
    }

    /// Records that a device connected: creates its entry on the first connect (with the
    /// HA user and user agent of an HA panel browser). Returns `true` if it was new. The
    /// time reaches the file at most every [`LAST_SEEN_WRITE_MS`].
    pub fn touch(
        &mut self,
        key: DeviceKey,
        first_user: Option<&str>,
        agent: Option<&str>,
        now_ms: u64,
    ) -> bool {
        let created = !self.devices.contains_key(&key);
        let d = self.devices.entry(key).or_default();
        d.last_seen_ms = d.last_seen_ms.max(now_ms);
        if created {
            d.first_user = first_user.map(|u| u.chars().take(64).collect::<String>().into());
            d.agent = agent.map(|a| a.chars().take(MAX_AGENT_CHARS).collect::<String>().into());
        }
        let written = self.seen_written.get(&key).copied().unwrap_or(0);
        if created || now_ms.saturating_sub(written) >= LAST_SEEN_WRITE_MS {
            match self.save() {
                Ok(()) => {
                    self.seen_written.insert(key, now_ms);
                }
                Err(e) => tracing::warn!(error = %e, "cannot record the device's last connection"),
            }
        }
        created
    }

    /// Whether `key` may have an entry: always for a known device and for paired ones; a
    /// new browser only below [`MAX_BROWSERS`], else in place of the browser that was
    /// seen least recently, if that one is [`STALE_BROWSER_MS`] old (review M2). The
    /// next [`Self::touch`] writes the file.
    pub fn admit(&mut self, key: DeviceKey, now_ms: u64) -> bool {
        if !matches!(key, DeviceKey::Browser(_)) || self.devices.contains_key(&key) {
            return true;
        }
        let browsers = self
            .devices
            .keys()
            .filter(|k| matches!(k, DeviceKey::Browser(_)))
            .count();
        if browsers < MAX_BROWSERS {
            return true;
        }
        let stale = self
            .devices
            .iter()
            .filter(|(k, _)| matches!(k, DeviceKey::Browser(_)))
            .min_by_key(|(_, d)| d.last_seen_ms)
            .filter(|(_, d)| now_ms.saturating_sub(d.last_seen_ms) >= STALE_BROWSER_MS)
            .map(|(k, _)| *k);
        match stale {
            Some(old) => {
                tracing::info!("device list full: dropping the browser seen least recently");
                self.devices.remove(&old);
                self.seen_written.remove(&old);
                true
            }
            None => false,
        }
    }

    /// Forgets a device. `false` if it was not stored.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be written (the device stays).
    pub fn remove(&mut self, key: &DeviceKey) -> Result<bool, StoreError> {
        let Some(old) = self.devices.remove(key) else {
            return Ok(false);
        };
        if let Err(e) = self.save() {
            self.devices.insert(*key, old);
            return Err(e);
        }
        self.seen_written.remove(key);
        Ok(true)
    }

    /// Every stored device.
    pub fn entries(&self) -> impl Iterator<Item = (&DeviceKey, &StoredDevice)> {
        self.devices.iter()
    }

    fn commit(&mut self, key: DeviceKey, next: StoredDevice) -> Result<u64, StoreError> {
        let rev = next.rev;
        let old = self.devices.insert(key, next);
        if let Err(e) = self.save() {
            match old {
                Some(o) => self.devices.insert(key, o),
                None => self.devices.remove(&key),
            };
            return Err(e);
        }
        Ok(rev)
    }

    fn save(&self) -> Result<(), StoreError> {
        let file = File {
            device: self
                .devices
                .iter()
                .map(|(k, d)| FileDevice::from_stored(k, d))
                .collect(),
        };
        let text = toml::to_string(&file).map_err(|e| StoreError::Parse {
            path: self.path.clone(),
            msg: e.to_string(),
        })?;
        write_private(&self.path, text.as_bytes())
    }

    /// The file this store writes.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Splits a sent profile into global values (no per-house keys) and the values for
/// `house` (per-house keys only).
fn split(mut own: Profile, house: &str) -> (Values, Values) {
    own.values.retain(|k, _| !k.per_house());
    let mut house_values = own.houses.remove(house).unwrap_or_default();
    house_values.retain(|k, _| k.per_house());
    (own.values, house_values)
}

fn sanitize_defaults(mut p: Profile) -> Profile {
    p.values.retain(|k, _| k.defaultable() && !k.per_house());
    p.houses.clear();
    p.locks.clear();
    p
}

/// `"local"`, `"paired:<id>"` or `"browser:<32 hex>"`.
pub fn key_str(key: &DeviceKey) -> String {
    match key {
        DeviceKey::Local => "local".into(),
        DeviceKey::Paired(id) => format!("paired:{}", id.0),
        DeviceKey::Browser(b) => format!("browser:{}", crate::pairing::hex(b)),
    }
}

/// Parses [`key_str`]'s output.
pub fn parse_key(s: &str) -> Option<DeviceKey> {
    if s == "local" {
        return Some(DeviceKey::Local);
    }
    if let Some(id) = s.strip_prefix("paired:") {
        return id.parse().ok().map(|n| DeviceKey::Paired(DeviceId(n)));
    }
    let hex = s.strip_prefix("browser:")?;
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(DeviceKey::Browser(out))
}

type FileValues = BTreeMap<String, String>;

#[derive(Serialize, Deserialize, Default)]
struct File {
    #[serde(default)]
    device: Vec<FileDevice>,
}

#[derive(Serialize, Deserialize)]
struct FileDevice {
    key: String,
    #[serde(default)]
    rev: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default)]
    last_seen_ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    locks: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: FileValues,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    houses: BTreeMap<String, FileValues>,
}

/// String keys to [`FieldKey`]s; unknown keys (a newer version's) are skipped.
fn values_from_file(v: FileValues) -> Values {
    v.into_iter()
        .filter_map(|(k, v)| Some((FieldKey::parse(&k)?, v.into_boxed_str())))
        .collect()
}

fn values_to_file(v: &Values) -> FileValues {
    v.iter()
        .map(|(k, v)| (k.as_str().to_owned(), v.to_string()))
        .collect()
}

impl FileDevice {
    fn into_stored(self) -> StoredDevice {
        StoredDevice {
            own: Profile {
                values: values_from_file(self.values),
                houses: self
                    .houses
                    .into_iter()
                    .map(|(h, v)| (h.into_boxed_str(), values_from_file(v)))
                    .collect(),
                locks: self
                    .locks
                    .iter()
                    .filter_map(|k| FieldKey::parse(k))
                    .collect(),
            },
            rev: self.rev,
            first_user: self.first_user.map(String::into_boxed_str),
            agent: self.agent.map(String::into_boxed_str),
            last_seen_ms: self.last_seen_ms,
        }
    }

    fn from_stored(key: &DeviceKey, d: &StoredDevice) -> Self {
        Self {
            key: key_str(key),
            rev: d.rev,
            first_user: d.first_user.as_deref().map(Into::into),
            agent: d.agent.as_deref().map(Into::into),
            last_seen_ms: d.last_seen_ms,
            locks: d.own.locks.iter().map(|k| k.as_str().to_owned()).collect(),
            values: values_to_file(&d.own.values),
            houses: d
                .own
                .houses
                .iter()
                .map(|(h, v)| (h.to_string(), values_to_file(v)))
                .collect(),
        }
    }
}

/// A short label for an HA panel browser's user agent: "<browser> <platform>" such as
/// "Safari iPad" (design §4.1, review M3); "Browser" for anything unknown.
pub fn agent_label(agent: &str) -> String {
    let has = |s: &str| agent.contains(s);
    let browser = if has("Home Assistant/") {
        "HA app"
    } else if has("Edg/") || has("EdgiOS/") || has("EdgA/") {
        "Edge"
    } else if has("Firefox/") || has("FxiOS/") {
        "Firefox"
    } else if has("Chrome/") || has("CriOS/") {
        "Chrome"
    } else if has("Safari/") || has("AppleWebKit/") {
        "Safari"
    } else {
        return "Browser".to_owned();
    };
    let platform = if has("iPad") {
        "iPad"
    } else if has("iPhone") {
        "iPhone"
    } else if has("Android") {
        "Android"
    } else if has("Windows") {
        "Windows"
    } else if has("Macintosh") || has("Mac OS X") {
        "Mac"
    } else if has("Linux") || has("X11") {
        "Linux"
    } else {
        return browser.to_owned();
    };
    format!("{browser} {platform}")
}

/// `name` trimmed and cut to [`MAX_NAME_CHARS`].
fn capped_name(name: &str) -> String {
    name.trim().chars().take(MAX_NAME_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("fl-prof-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("hub").join("device-profiles.toml")
    }

    fn own(pairs: &[(FieldKey, &str)]) -> Profile {
        Profile {
            values: pairs.iter().map(|&(k, v)| (k, v.into())).collect(),
            ..Profile::default()
        }
    }

    const TABLET: DeviceKey = DeviceKey::Browser([0xab; 16]);

    #[test]
    fn store_round_trips_and_keeps_mode_0600() {
        let path = temp_file("rt");
        let mut s = ProfileStore::open(path.clone()).unwrap();
        assert!(s.touch(TABLET, Some("Kim"), Some("Safari iPad"), 1_000));
        let mut p = own(&[(FieldKey::ThemeDark, "Neon"), (FieldKey::Name, "Hall")]);
        p.houses.insert(
            "home".into(),
            [(FieldKey::LocationRoom, "hall".into())].into(),
        );
        s.set_own(TABLET, "home", p, 0, Writer::Device, 2_000)
            .unwrap();
        s.set_locks(TABLET, [FieldKey::ThemeDark].into()).unwrap();
        s.set_own(
            DeviceKey::Paired(DeviceId(3)),
            "home",
            own(&[(FieldKey::Language, "de")]),
            0,
            Writer::Device,
            3_000,
        )
        .unwrap();

        let back = ProfileStore::open(path.clone()).unwrap();
        assert_eq!(back.devices, s.devices);
        let d = back.get(&TABLET).unwrap();
        assert_eq!(d.first_user.as_deref(), Some("Kim"));
        assert_eq!(
            d.own.value(FieldKey::LocationRoom, Some("home")),
            Some("hall")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_world_readable_file() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_file("perm");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            ProfileStore::open(path),
            Err(StoreError::InsecurePermissions { .. })
        ));
    }

    #[test]
    fn set_own_rejects_locked_field() {
        let path = temp_file("lock");
        let mut s = ProfileStore::open(path.clone()).unwrap();
        s.set_own(
            TABLET,
            "home",
            own(&[(FieldKey::ThemeDark, "Ember")]),
            0,
            Writer::Device,
            1,
        )
        .unwrap();
        s.set_locks(TABLET, [FieldKey::ThemeDark].into()).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        let rev = s.view(&TABLET).rev;

        let err = s
            .set_own(
                TABLET,
                "home",
                own(&[(FieldKey::ThemeDark, "Neon")]),
                rev,
                Writer::Device,
                2,
            )
            .unwrap_err();
        assert!(
            matches!(err, SetError::Locked(FieldKey::ThemeDark)),
            "{err:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            before,
            "file unchanged"
        );

        // sending the locked value unchanged is fine (clients send the whole layer)
        s.set_own(
            TABLET,
            "home",
            own(&[(FieldKey::ThemeDark, "Ember"), (FieldKey::Language, "de")]),
            rev,
            Writer::Device,
            3,
        )
        .unwrap();
        // an admin is not bound by the lock
        let rev = s.view(&TABLET).rev;
        s.set_own(
            TABLET,
            "home",
            own(&[(FieldKey::ThemeDark, "Neon")]),
            rev,
            Writer::Admin,
            4,
        )
        .unwrap();
        assert_eq!(
            s.view(&TABLET).get(FieldKey::ThemeDark, None).0,
            Some("Neon")
        );
    }

    #[test]
    fn stale_base_rev_is_a_conflict() {
        let mut s = ProfileStore::open(temp_file("stale")).unwrap();
        s.set_own(
            TABLET,
            "home",
            own(&[(FieldKey::Motion, "reduced")]),
            0,
            Writer::Device,
            1,
        )
        .unwrap();
        let err = s
            .set_own(
                TABLET,
                "home",
                own(&[(FieldKey::Motion, "full")]),
                0,
                Writer::Device,
                2,
            )
            .unwrap_err();
        assert!(matches!(err, SetError::Conflict { base: 0 }));
        assert_eq!(
            s.view(&TABLET).get(FieldKey::Motion, None).0,
            Some("reduced")
        );
    }

    #[test]
    fn rev_increments_per_write() {
        let mut s = ProfileStore::open(temp_file("rev")).unwrap();
        assert_eq!(s.view(&TABLET).rev, 0);
        let r1 = s
            .set_own(TABLET, "home", own(&[]), 0, Writer::Device, 1)
            .unwrap();
        let r2 = s.set_locks(TABLET, BTreeSet::new()).unwrap();
        let r3 = s
            .set_own(TABLET, "home", own(&[]), r2, Writer::Device, 2)
            .unwrap();
        assert_eq!((r1, r2, r3), (1, 2, 3));
        assert_eq!(s.view(&TABLET).rev, 3);
    }

    #[test]
    fn other_houses_survive_a_write() {
        let mut s = ProfileStore::open(temp_file("houses")).unwrap();
        let mut p = own(&[]);
        p.houses.insert(
            "cabin".into(),
            [(FieldKey::LocationRoom, "loft".into())].into(),
        );
        s.set_own(TABLET, "cabin", p, 0, Writer::Device, 1).unwrap();
        let mut p = own(&[(FieldKey::LocationRoom, "ignored: not per house here")]);
        p.houses.insert(
            "home".into(),
            [(FieldKey::LocationRoom, "hall".into())].into(),
        );
        s.set_own(TABLET, "home", p, 1, Writer::Device, 2).unwrap();
        let v = s.view(&TABLET);
        assert_eq!(v.get(FieldKey::LocationRoom, Some("cabin")).0, Some("loft"));
        assert_eq!(v.get(FieldKey::LocationRoom, Some("home")).0, Some("hall"));
        assert!(
            v.own.values.is_empty(),
            "per-house key never lands in the global values"
        );
    }

    #[test]
    fn defaults_drop_name_quality_and_per_house_keys() {
        let mut s = ProfileStore::open(temp_file("def")).unwrap();
        let mut p = own(&[
            (FieldKey::ThemeDark, "Neon"),
            (FieldKey::Quality, "ultra"),
            (FieldKey::Name, "x"),
        ]);
        p.houses.insert(
            "home".into(),
            [(FieldKey::LocationRoom, "hall".into())].into(),
        );
        p.locks.insert(FieldKey::ThemeDark);
        assert_eq!(s.set_defaults(p), 1);
        let d = s.defaults();
        assert_eq!(
            d.values.keys().copied().collect::<Vec<_>>(),
            [FieldKey::ThemeDark]
        );
        assert!(d.houses.is_empty() && d.locks.is_empty());
        assert_eq!(
            s.view(&TABLET).get(FieldKey::ThemeDark, None),
            (Some("Neon"), floorlight_protocol::Source::Default)
        );
    }

    #[test]
    fn touch_creates_once_and_debounces_last_seen() {
        let path = temp_file("touch");
        let mut s = ProfileStore::open(path.clone()).unwrap();
        assert!(s.touch(TABLET, Some("Kim"), Some("Firefox"), 1_000));
        assert!(!s.touch(TABLET, Some("Other"), Some("Chrome"), 2_000));
        let d = s.get(&TABLET).unwrap();
        assert_eq!(d.first_user.as_deref(), Some("Kim"), "first user stays");
        assert_eq!(d.last_seen_ms, 2_000, "in memory at once");
        let on_disk = ProfileStore::open(path.clone()).unwrap();
        assert_eq!(
            on_disk.get(&TABLET).unwrap().last_seen_ms,
            1_000,
            "not written yet"
        );
        s.touch(TABLET, None, None, 1_000 + LAST_SEEN_WRITE_MS);
        let on_disk = ProfileStore::open(path).unwrap();
        assert_eq!(
            on_disk.get(&TABLET).unwrap().last_seen_ms,
            1_000 + LAST_SEEN_WRITE_MS
        );
    }

    #[test]
    fn remove_forgets_the_device() {
        let path = temp_file("rm");
        let mut s = ProfileStore::open(path.clone()).unwrap();
        s.touch(TABLET, None, None, 1);
        assert!(s.remove(&TABLET).unwrap());
        assert!(!s.remove(&TABLET).unwrap());
        assert!(ProfileStore::open(path).unwrap().get(&TABLET).is_none());
    }

    fn full_device(s: &mut ProfileStore, key: DeviceKey, name: &str, room: &str, theme: &str) {
        let mut p = own(&[(FieldKey::Name, name), (FieldKey::ThemeDark, theme)]);
        p.houses.insert(
            "home".into(),
            [
                (FieldKey::LocationRoom, room.into()),
                (FieldKey::HiddenRooms, "attic".into()),
            ]
            .into(),
        );
        let rev = s.view(&key).rev;
        s.set_own(key, "home", p, rev, Writer::Admin, 1).unwrap();
    }

    #[test]
    fn copy_from_skips_name_location_and_locks() {
        let mut s = ProfileStore::open(temp_file("copy")).unwrap();
        let src = DeviceKey::Paired(DeviceId(1));
        full_device(&mut s, src, "Kitchen", "kitchen", "Neon");
        s.set_locks(src, [FieldKey::ThemeDark].into()).unwrap();
        full_device(&mut s, TABLET, "Hall", "hall", "Ember");
        s.set_locks(TABLET, [FieldKey::Language].into()).unwrap();
        let before = s.view(&TABLET).rev;
        let rev = s.copy_from(&src, TABLET, "home").unwrap();
        assert_eq!(rev, before + 1);
        let v = s.view(&TABLET);
        assert_eq!(v.get(FieldKey::ThemeDark, None).0, Some("Neon"), "copied");
        assert_eq!(v.get(FieldKey::HiddenRooms, Some("home")).0, Some("attic"));
        assert_eq!(v.get(FieldKey::Name, None).0, Some("Hall"), "own name kept");
        assert_eq!(v.get(FieldKey::LocationRoom, Some("home")).0, Some("hall"));
        assert_eq!(v.own.locks, [FieldKey::Language].into(), "own locks kept");
    }

    #[test]
    fn reset_keeps_name_and_locks() {
        let mut s = ProfileStore::open(temp_file("reset")).unwrap();
        full_device(&mut s, TABLET, "Hall", "hall", "Neon");
        // a write sends the whole global layer plus the values of one house
        let mut cabin = s.view(&TABLET).own;
        cabin.houses.insert(
            "cabin".into(),
            [(FieldKey::LocationRoom, "loft".into())].into(),
        );
        let rev = s.view(&TABLET).rev;
        s.set_own(TABLET, "cabin", cabin, rev, Writer::Admin, 2)
            .unwrap();
        s.set_locks(TABLET, [FieldKey::ThemeDark].into()).unwrap();
        s.reset(TABLET, "home").unwrap();
        let v = s.view(&TABLET);
        assert_eq!(
            v.own.values.keys().copied().collect::<Vec<_>>(),
            [FieldKey::Name]
        );
        assert_eq!(v.get(FieldKey::LocationRoom, Some("home")).0, None);
        assert_eq!(
            v.get(FieldKey::LocationRoom, Some("cabin")).0,
            Some("loft"),
            "other house kept"
        );
        assert!(v.is_locked(FieldKey::ThemeDark));
    }

    #[test]
    fn rename_sets_and_clears_the_name() {
        let mut s = ProfileStore::open(temp_file("rename")).unwrap();
        s.rename(TABLET, "  Wall tablet ").unwrap();
        assert_eq!(
            s.view(&TABLET).get(FieldKey::Name, None).0,
            Some("Wall tablet")
        );
        s.rename(TABLET, "").unwrap();
        assert_eq!(s.view(&TABLET).get(FieldKey::Name, None).0, None);
    }

    /// Review M3: an HA panel browser is listed as "<browser> <platform>", not with its
    /// raw user agent.
    #[test]
    fn agent_label_is_browser_and_platform() {
        let cases = [
            (
                "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
                "Safari iPad",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0 Mobile/15E148 Safari/604.1",
                "Chrome iPhone",
            ),
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15",
                "Safari Mac",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
                "Edge Windows",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                "Chrome Windows",
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
                "Firefox Linux",
            ),
            (
                "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
                "Chrome Android",
            ),
            (
                "Home Assistant/2024.11.1 (io.robbie.HomeAssistant; build:2024.1103; iOS 18.1.0) Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
                "HA app iPhone",
            ),
            ("curl/8.0", "Browser"),
            ("", "Browser"),
        ];
        for (agent, label) in cases {
            assert_eq!(agent_label(agent), label, "{agent}");
        }
    }

    /// Review M2: past [`MAX_BROWSERS`] a new HA panel browser gets no entry, unless a
    /// browser unseen for [`STALE_BROWSER_MS`] makes room.
    #[test]
    fn identify_beyond_max_devices_creates_no_entry() {
        let mut s = ProfileStore::open(temp_file("cap")).unwrap();
        let browser = |n: usize| {
            let mut id = [0u8; 16];
            id[..8].copy_from_slice(&(n as u64).to_le_bytes());
            DeviceKey::Browser(id)
        };
        for n in 0..MAX_BROWSERS {
            // the first one was last seen at 1, the others recently
            let seen = if n == 0 { 1 } else { STALE_BROWSER_MS };
            assert!(s.admit(browser(n), seen));
            s.touch(browser(n), Some("kim"), None, seen);
        }
        let new = browser(MAX_BROWSERS);
        assert!(!s.admit(new, STALE_BROWSER_MS), "full, nothing stale");
        assert!(s.get(&new).is_none());
        assert!(s.admit(browser(5), STALE_BROWSER_MS), "a known one stays");
        assert!(
            s.admit(
                DeviceKey::Paired(floorlight_protocol::DeviceId(1)),
                STALE_BROWSER_MS
            ),
            "paired devices are not capped"
        );

        let later = STALE_BROWSER_MS + 1;
        assert!(s.admit(new, later), "the stale browser makes room");
        assert!(s.get(&browser(0)).is_none(), "the stale one is gone");
        s.touch(new, Some("kim"), None, later);
        assert!(s.get(&new).is_some());
    }

    /// Review N1: a device's own name is capped like an admin's rename.
    #[test]
    fn own_name_is_capped_like_a_rename() {
        let mut s = ProfileStore::open(temp_file("ownname")).unwrap();
        let long = format!("  {}  ", "n".repeat(100));
        s.set_own(
            TABLET,
            "home",
            own(&[(FieldKey::Name, &long)]),
            0,
            Writer::Device,
            1,
        )
        .unwrap();
        let name = s
            .view(&TABLET)
            .get(FieldKey::Name, None)
            .0
            .map(str::to_owned);
        assert_eq!(name, Some("n".repeat(MAX_NAME_CHARS)));
    }

    #[test]
    fn oversized_values_are_refused() {
        let mut s = ProfileStore::open(temp_file("big")).unwrap();
        let big = "x".repeat(MAX_VALUE_BYTES + 1);
        let err = s
            .set_own(
                TABLET,
                "home",
                own(&[(FieldKey::Name, &big)]),
                0,
                Writer::Device,
                1,
            )
            .unwrap_err();
        assert!(matches!(err, SetError::TooLarge));
        assert!(s.get(&TABLET).is_none());
    }

    #[test]
    fn device_keys_round_trip_as_text() {
        for k in [DeviceKey::Local, DeviceKey::Paired(DeviceId(42)), TABLET] {
            assert_eq!(parse_key(&key_str(&k)), Some(k));
        }
        assert_eq!(parse_key("browser:zz"), None);
        assert_eq!(parse_key("paired:x"), None);
        assert_eq!(parse_key("browser:éééééééééééééééé"), None);
    }

    #[test]
    fn unknown_field_names_from_a_newer_version_are_skipped() {
        let path = temp_file("unknown");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_private(
            &path,
            b"[[device]]\nkey = \"local\"\nrev = 2\n[device.values]\ntheme_dark = \"Neon\"\nfuture_thing = \"x\"\n",
        )
        .unwrap();
        let s = ProfileStore::open(path).unwrap();
        let d = s.get(&DeviceKey::Local).unwrap();
        assert_eq!(d.rev, 2);
        assert_eq!(d.own.values.len(), 1);
    }
}
