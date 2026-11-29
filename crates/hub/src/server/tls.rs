//! The hub's TLS certificate: self-signed on first start (rcgen, ECDSA P-256) or the
//! user's own files. Native clients pin its SHA-256 fingerprint (ADR 0037).

use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::store::{StoreError, check_private, write_private};

const CERT_FILE: &str = "cert.pem";
const KEY_FILE: &str = "key.pem";
/// The self-signed certificate is valid this long.
const VALID_YEARS: i32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum CertError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{}: {msg}", path.display())]
    Pem {
        path: std::path::PathBuf,
        msg: String,
    },
    #[error("cannot create the hub certificate: {0}")]
    Generate(String),
    #[error("TLS setup failed: {0}")]
    Tls(String),
}

/// The certificate chain and key the hub serves.
pub struct HubCert {
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    fingerprint: [u8; 32],
}

/// SHA-256 of a DER certificate.
pub fn fingerprint_of(cert: &[u8]) -> [u8; 32] {
    crate::pairing::token_hash_bytes(cert)
}

fn pem_err(path: &Path, e: impl std::fmt::Display) -> CertError {
    CertError::Pem {
        path: path.to_path_buf(),
        msg: e.to_string(),
    }
}

/// A host name for the certificate's SAN (pinning ignores names; browsers show it).
fn host_name() -> String {
    let raw = std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
        })
        .unwrap_or_default();
    let name: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
        .collect();
    if name.is_empty() {
        "floorlight-hub".into()
    } else {
        name
    }
}

/// The current year, from the system clock.
fn this_year() -> i32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    1970 + i32::try_from(secs / 31_556_952).unwrap_or(0)
}

/// The fingerprint of the hub's own certificate in `dir`, if it exists (for the CLI).
pub fn stored_fingerprint(dir: &Path) -> Option<[u8; 32]> {
    let first = CertificateDer::pem_file_iter(dir.join(CERT_FILE))
        .ok()?
        .next()?
        .ok()?;
    Some(fingerprint_of(&first))
}

impl HubCert {
    /// Loads `cert.pem` and `key.pem` from `dir`, or creates and stores them (0600).
    pub fn load_or_create(dir: &Path) -> Result<Self, CertError> {
        let cert = dir.join(CERT_FILE);
        let key = dir.join(KEY_FILE);
        if check_private(&key)? && cert.exists() {
            return Self::from_files(&cert, &key);
        }
        let (c, cert_pem, key_pem) = Self::generate()?;
        write_private(&cert, cert_pem.as_bytes())?;
        write_private(&key, key_pem.as_bytes())?;
        tracing::info!(path = %cert.display(), "created the hub certificate");
        Ok(c)
    }

    /// The user's own certificate chain and key (PEM), for HTTPS in browsers. The key file
    /// must be private (0600).
    pub fn user_cert(cert: &Path, key: &Path) -> Result<Self, CertError> {
        if !check_private(key)? {
            return Err(pem_err(key, "not found"));
        }
        Self::from_files(cert, key)
    }

    fn from_files(cert: &Path, key: &Path) -> Result<Self, CertError> {
        let chain = CertificateDer::pem_file_iter(cert)
            .map_err(|e| pem_err(cert, e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| pem_err(cert, e))?;
        let first = chain
            .first()
            .ok_or_else(|| pem_err(cert, "no certificate"))?;
        let fingerprint = fingerprint_of(first);
        let key = PrivateKeyDer::from_pem_file(key).map_err(|e| pem_err(key, e))?;
        Ok(Self {
            chain,
            key,
            fingerprint,
        })
    }

    /// A new self-signed certificate, with its PEM files.
    fn generate() -> Result<(Self, String, String), CertError> {
        let g = |e: rcgen::Error| CertError::Generate(e.to_string());
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(g)?;
        let mut params =
            rcgen::CertificateParams::new(vec![host_name(), "localhost".into()]).map_err(g)?;
        let year = this_year();
        params.not_before = rcgen::date_time_ymd(year - 1, 1, 1);
        params.not_after = rcgen::date_time_ymd(year + VALID_YEARS, 1, 1);
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "floorlight hub");
        let cert = params.self_signed(&key).map_err(g)?;
        let der = cert.der().clone();
        let this = Self {
            fingerprint: fingerprint_of(&der),
            chain: vec![der],
            key: PrivateKeyDer::try_from(key.serialize_der())
                .map_err(|e| CertError::Generate(e.to_string()))?,
        };
        Ok((this, cert.pem(), key.serialize_pem()))
    }

    /// SHA-256 of the end-entity certificate.
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    /// The rustls server configuration (TLS 1.2 and 1.3, `ring`, HTTP/1.1).
    pub fn server_config(&self) -> Result<Arc<rustls::ServerConfig>, CertError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| CertError::Tls(e.to_string()))?
            .with_no_client_auth()
            .with_single_cert(self.chain.clone(), self.key.clone_key())
            .map_err(|e| CertError::Tls(e.to_string()))?;
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(cfg))
    }
}
