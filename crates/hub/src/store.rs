//! `hub/devices.toml`: the paired devices with the SHA-256 of their tokens (mode 0600).
//!
//! ```toml
//! next_id = 2
//!
//! [[device]]
//! id = 1
//! name = "Kitchen panel"
//! role = "controller"
//! token_sha256 = "…64 hex…"
//! paired_ms = 1764400000000
//! last_seen_ms = 1764400000000
//! ```

use std::path::{Path, PathBuf};

use floorlight_protocol::{DeviceId, DeviceInfo, Role};
use serde::{Deserialize, Serialize};

use crate::pairing::{Token, ct_eq, hex, token_hash};
use crate::roles;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{} has mode {mode:o}; run `chmod 600 {}`", path.display(), path.display())]
    InsecurePermissions { path: PathBuf, mode: u32 },
    #[error("{} is invalid: {msg}", path.display())]
    Parse { path: PathBuf, msg: String },
    #[error("cannot access {}: {msg}", path.display())]
    Io { path: PathBuf, msg: String },
}

fn io_err(path: &Path, e: std::io::Error) -> StoreError {
    StoreError::Io {
        path: path.to_path_buf(),
        msg: e.to_string(),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Device {
    id: u32,
    name: String,
    role: String,
    token_sha256: String,
    paired_ms: u64,
    last_seen_ms: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    /// The id of the next paired device: ids are never reused, so a revoked device's
    /// id cannot reach a new one (review M7). Missing in older files.
    #[serde(default)]
    next_id: u32,
    #[serde(default)]
    device: Vec<Device>,
}

/// The paired devices.
#[derive(Default)]
pub struct DeviceStore {
    devices: Vec<(Device, Role, [u8; 32])>,
    next_id: u32,
}

/// Refuses a file group or others can access (Unix). `Ok(false)`: it does not exist.
pub fn check_private(path: &Path) -> Result<bool, StoreError> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err(path, e)),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(StoreError::InsecurePermissions {
                path: path.to_path_buf(),
                mode,
            });
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    Ok(true)
}

/// Writes `bytes` atomically with mode 0600, creating the parent directory.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io_err(dir, e))?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp).map_err(|e| io_err(&tmp, e))?;
    f.write_all(bytes).map_err(|e| io_err(&tmp, e))?;
    f.sync_all().map_err(|e| io_err(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| io_err(path, e))
}

fn parse_hash(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

impl DeviceStore {
    /// Loads the store; a missing file is an empty store.
    pub fn load(path: &Path) -> Result<Self, StoreError> {
        if !check_private(path)? {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).map_err(|e| io_err(path, e))?;
        let file: File = toml::from_str(&text).map_err(|e| StoreError::Parse {
            path: path.to_path_buf(),
            msg: e.message().to_string(),
        })?;
        let highest = file.device.iter().map(|d| d.id).max().unwrap_or(0);
        let next_id = file.next_id.max(highest.saturating_add(1));
        let mut devices = Vec::with_capacity(file.device.len());
        for d in file.device {
            let bad = |what: &str| StoreError::Parse {
                path: path.to_path_buf(),
                msg: format!("device {}: {what}", d.id),
            };
            let role = roles::parse(&d.role).ok_or_else(|| bad("unknown role"))?;
            let hash = parse_hash(&d.token_sha256).ok_or_else(|| bad("bad token hash"))?;
            devices.push((d, role, hash));
        }
        Ok(Self { devices, next_id })
    }

    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        let file = File {
            next_id: self.next_id,
            device: self.devices.iter().map(|(d, _, _)| d.clone()).collect(),
        };
        let text = toml::to_string(&file).map_err(|e| StoreError::Parse {
            path: path.to_path_buf(),
            msg: e.to_string(),
        })?;
        write_private(path, text.as_bytes())
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    /// Adds a device for a freshly issued token.
    pub fn add(&mut self, name: &str, role: Role, token: &Token, now_ms: u64) -> DeviceId {
        let highest = self.devices.iter().map(|(d, _, _)| d.id).max().unwrap_or(0);
        let id = self.next_id.max(highest.saturating_add(1)).max(1);
        self.next_id = id.saturating_add(1);
        let hash = token_hash(token.as_str());
        self.devices.push((
            Device {
                id,
                name: name.chars().take(64).collect(),
                role: roles::name(role).into(),
                token_sha256: hex(&hash),
                paired_ms: now_ms,
                last_seen_ms: now_ms,
            },
            role,
            hash,
        ));
        DeviceId(id)
    }

    /// Removes a device; `false` if it did not exist.
    pub fn revoke(&mut self, id: DeviceId) -> bool {
        let before = self.devices.len();
        self.devices.retain(|(d, _, _)| d.id != id.0);
        self.devices.len() != before
    }

    /// Whether `id` is (still) paired.
    pub fn contains(&self, id: DeviceId) -> bool {
        self.devices.iter().any(|(d, _, _)| d.id == id.0)
    }

    /// The device a token belongs to. Compares every stored hash in constant time.
    pub fn check(&self, token: &str) -> Option<(DeviceId, Role)> {
        let hash = token_hash(token);
        let mut found = None;
        for (d, role, h) in &self.devices {
            if ct_eq(h, &hash) {
                found = Some((DeviceId(d.id), *role));
            }
        }
        found
    }

    /// Records a connection (kept in memory; written with the next save).
    pub fn touch(&mut self, id: DeviceId, now_ms: u64) {
        if let Some((d, _, _)) = self.devices.iter_mut().find(|(d, _, _)| d.id == id.0) {
            d.last_seen_ms = now_ms;
        }
    }

    /// The device's last-seen time (in memory).
    pub fn last_seen(&self, id: DeviceId) -> Option<u64> {
        self.devices
            .iter()
            .find(|(d, _, _)| d.id == id.0)
            .map(|(d, _, _)| d.last_seen_ms)
    }

    pub fn list(&self) -> Vec<DeviceInfo> {
        self.devices
            .iter()
            .map(|(d, role, _)| DeviceInfo {
                id: DeviceId(d.id),
                name: d.name.as_str().into(),
                role: *role,
                paired_ms: d.paired_ms,
                last_seen_ms: d.last_seen_ms,
            })
            .collect()
    }

    /// Info for one paired device (P8.3.3, sent in `Welcome` to connecting clients).
    pub fn get(&self, id: DeviceId) -> Option<DeviceInfo> {
        self.devices
            .iter()
            .find(|(d, _, _)| d.id == id.0)
            .map(|(d, role, _)| DeviceInfo {
                id: DeviceId(d.id),
                name: d.name.as_str().into(),
                role: *role,
                paired_ms: d.paired_ms,
                last_seen_ms: d.last_seen_ms,
            })
    }
}
