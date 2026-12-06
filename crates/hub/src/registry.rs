//! The hub host's device state: pairing codes plus the device store and its file. Owned
//! by the I/O loop, like the [`Fanout`](crate::fanout::Fanout).

use std::path::PathBuf;

use floorlight_protocol::{DeviceId, PairRequest, PairResponse, Role, ServerMsg};

use crate::fanout::AdminRequest;
use crate::pairing::{Code, PairError, Pairing};
use crate::store::{DeviceStore, StoreError};

/// The last-seen time of a device reaches the disk at most this often (10 min).
pub const LAST_SEEN_WRITE_MS: u64 = 10 * 60 * 1000;

pub struct Registry {
    pairing: Pairing,
    store: DeviceStore,
    path: PathBuf,
    fingerprint: Option<[u8; 32]>,
    /// Per device: when its last-seen time was last written.
    seen_written: Vec<(DeviceId, u64)>,
}

impl Registry {
    /// Loads `devices.toml` (refused if group or others can read it).
    pub fn open(path: PathBuf) -> Result<Self, StoreError> {
        Ok(Self {
            pairing: Pairing::new(),
            store: DeviceStore::load(&path)?,
            path,
            fingerprint: None,
            seen_written: Vec::new(),
        })
    }

    /// The hub certificate's fingerprint, sent along with every new code.
    pub fn set_fingerprint(&mut self, fp: Option<[u8; 32]>) {
        self.fingerprint = fp;
    }

    /// Whether `device` is still paired (a revoke may land between the token check and
    /// the session's open; review M7).
    pub fn is_paired(&self, device: DeviceId) -> bool {
        self.store.contains(device)
    }

    /// The paired device's info, if still paired (P8.3.3).
    pub fn device_info(&self, device: DeviceId) -> Option<floorlight_protocol::DeviceInfo> {
        self.store.get(device)
    }

    /// Every paired device.
    pub fn devices(&self) -> Vec<floorlight_protocol::DeviceInfo> {
        self.store.list()
    }

    /// No device is paired yet (first start: issue an admin code).
    pub fn is_empty(&self) -> bool {
        self.store.is_empty()
    }

    pub fn issue(&mut self, role: Role, now_ms: u64) -> Code {
        self.pairing.issue(role, now_ms)
    }

    /// Redeems a code and stores the new device.
    pub fn pair(
        &mut self,
        req: &PairRequest,
        cert_fp: Option<&[u8; 32]>,
        now_ms: u64,
    ) -> Result<PairResponse, PairError> {
        let (token, role) = self.pairing.redeem(req, cert_fp, now_ms)?;
        let name = if req.name.trim().is_empty() {
            "device"
        } else {
            req.name.trim()
        };
        let device = self.store.add(name, role, &token, now_ms);
        if let Err(e) = self.store.save(&self.path) {
            tracing::error!(error = %e, "cannot save the paired device");
            self.store.revoke(device);
            return Err(PairError::Unavailable);
        }
        tracing::info!(device = device.0, ?role, "device paired");
        Ok(PairResponse {
            token: token.as_str().into(),
            role,
            device,
        })
    }

    /// The device and role a token belongs to; records the connection. The time reaches
    /// `devices.toml` at most every [`LAST_SEEN_WRITE_MS`] per device (every connect and
    /// every page load authenticates; review M9); in between it is kept in memory and
    /// shown, and written with the next save.
    pub fn authenticate(&mut self, token: &str, now_ms: u64) -> Option<(DeviceId, Role)> {
        let found = self.store.check(token)?;
        // when this device's time was last written (the stored value before any touch)
        let slot = match self.seen_written.iter().position(|(d, _)| *d == found.0) {
            Some(i) => i,
            None => {
                let stored = self.store.last_seen(found.0).unwrap_or(0);
                self.seen_written.push((found.0, stored));
                self.seen_written.len() - 1
            }
        };
        self.store.touch(found.0, now_ms);
        if now_ms.saturating_sub(self.seen_written[slot].1) >= LAST_SEEN_WRITE_MS {
            match self.store.save(&self.path) {
                Ok(()) => self.seen_written[slot].1 = now_ms,
                Err(e) => tracing::warn!(error = %e, "cannot record the device's last connection"),
            }
        }
        Some(found)
    }

    /// Answers an admin request. The second value is a revoked device whose sessions the
    /// caller must close.
    pub fn admin(&mut self, req: AdminRequest, now_ms: u64) -> (ServerMsg, Option<DeviceId>) {
        match req {
            AdminRequest::ListDevices => (ServerMsg::Devices(self.store.list()), None),
            AdminRequest::RevokeDevice(id) => {
                let revoked = self.store.revoke(id);
                if revoked {
                    if let Err(e) = self.store.save(&self.path) {
                        tracing::error!(error = %e, "cannot save the device list after a revoke");
                    }
                    tracing::info!(device = id.0, "device revoked");
                }
                (ServerMsg::Devices(self.store.list()), revoked.then_some(id))
            }
            AdminRequest::GetHubSettings
            | AdminRequest::ListProfiles
            | AdminRequest::SetHubSettings(_)
            | AdminRequest::SetHaCredentials { .. }
            | AdminRequest::SetDashboards(_)
            | AdminRequest::ImportTheme { .. }
            | AdminRequest::ExportBundle { .. }
            | AdminRequest::ImportBundle { .. }
            | AdminRequest::ListBackups
            | AdminRequest::RestoreBackup(_)
            | AdminRequest::SelectHouse(_)
            | AdminRequest::HaLogin { .. }
            | AdminRequest::HaLoginMfa(_)
            | AdminRequest::HaLoginCancel => {
                // the core host answers these itself (it owns `hub.toml`)
                (ServerMsg::Devices(self.store.list()), None)
            }
            AdminRequest::IssueCode(role) => {
                let c = self.pairing.issue(role, now_ms);
                (
                    ServerMsg::PairCode {
                        code: c.code,
                        role: c.role,
                        expires_ms: c.expires_ms,
                        fingerprint: self.fingerprint,
                    },
                    None,
                )
            }
        }
    }
}
