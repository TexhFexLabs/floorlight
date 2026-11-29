//! The hub host's device state: pairing codes plus the device store and its file. Owned
//! by the I/O loop, like the [`Fanout`](crate::fanout::Fanout).

use std::path::PathBuf;

use floorlight_protocol::{DeviceId, PairRequest, PairResponse, Role, ServerMsg};

use crate::fanout::AdminRequest;
use crate::pairing::{Code, PairError, Pairing};
use crate::store::{DeviceStore, StoreError};

pub struct Registry {
    pairing: Pairing,
    store: DeviceStore,
    path: PathBuf,
    fingerprint: Option<[u8; 32]>,
}

impl Registry {
    /// Loads `devices.toml` (refused if group or others can read it).
    pub fn open(path: PathBuf) -> Result<Self, StoreError> {
        Ok(Self {
            pairing: Pairing::new(),
            store: DeviceStore::load(&path)?,
            path,
            fingerprint: None,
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
        cert_fp: &[u8; 32],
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

    /// The device and role a token belongs to; records the connection.
    pub fn authenticate(&mut self, token: &str, now_ms: u64) -> Option<(DeviceId, Role)> {
        let found = self.store.check(token)?;
        self.store.touch(found.0, now_ms);
        if let Err(e) = self.store.save(&self.path) {
            tracing::warn!(error = %e, "cannot record the device's last connection");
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
            | AdminRequest::SetHubSettings(_)
            | AdminRequest::SetHaCredentials { .. } => {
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
