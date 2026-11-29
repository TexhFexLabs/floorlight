//! Pairing codes and device tokens (ADR 0033, ADR 0037). Sans-io: time comes in as Unix
//! milliseconds.
//!
//! - A code is 6 digits, valid for [`CODE_TTL_MS`] and works once.
//! - [`PAIR_MAX_FAILS`] wrong, expired or mismatched attempts lock pairing for
//!   [`PAIR_LOCK_MS`], for everyone (not per peer: the hub serves one home).
//! - A token is 32 random bytes as hex; the store keeps only its SHA-256.

use floorlight_protocol::{PairRequest, Role};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac};

/// How long a pairing code is valid.
pub const CODE_TTL_MS: u64 = 300_000;
/// Failed attempts before pairing locks.
pub const PAIR_MAX_FAILS: u32 = 5;
/// How long pairing stays locked.
pub const PAIR_LOCK_MS: u64 = 60_000;

/// Expired codes are kept this long (so a late attempt says "expired"), then dropped.
const KEEP_EXPIRED_MS: u64 = 3_600_000;

/// An issued pairing code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub code: Box<str>,
    pub role: Role,
    pub expires_ms: u64,
}

/// A device token: 64 hex characters. Never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(Box<str>);

impl Token {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprints_are_grouped_in_fours() {
        let mut fp = [0u8; 32];
        fp[0] = 0xab;
        fp[1] = 0x12;
        let s = super::format_fingerprint(&fp);
        assert!(s.starts_with("AB12 0000 "), "{s}");
        assert_eq!(s.split(' ').count(), 16);
    }

    #[test]
    fn fingerprints_parse_back() {
        let fp = [0xa1; 32];
        let s = super::format_fingerprint(&fp);
        assert_eq!(super::parse_fingerprint(&s), Some(fp));
        assert_eq!(
            super::parse_fingerprint(&s.to_lowercase().replace(' ', ":")),
            Some(fp)
        );
        assert_eq!(super::parse_fingerprint("AB12"), None);
        assert_eq!(super::parse_fingerprint(&"zz".repeat(32)), None);
    }

    #[test]
    fn ct_eq_compares() {
        assert!(super::ct_eq(b"abc", b"abc"));
        assert!(!super::ct_eq(b"abc", b"abd"));
        assert!(!super::ct_eq(b"abc", b"ab"));
        assert!(super::ct_eq(b"", b""));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairError {
    /// No such code (or it was used already).
    Wrong,
    Expired,
    /// Too many failures; try again at `until_ms`.
    Locked {
        until_ms: u64,
    },
    /// The client saw another certificate than the hub's (a man in the middle).
    FingerprintMismatch,
    /// The hub could not store the new device (disk full, permissions). Not counted.
    Unavailable,
}

impl std::fmt::Display for PairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Wrong | Self::Expired => "invalid code",
            Self::Locked { .. } => "pairing is locked; try again in a minute",
            Self::FingerprintMismatch => "certificate fingerprint mismatch",
            Self::Unavailable => "the hub cannot store the pairing",
        })
    }
}

/// `HMAC-SHA256(key = code, msg = fingerprint)`: binds a pairing to the certificate the
/// client saw (ADR 0037).
pub fn fp_proof(code: &str, fingerprint: &[u8; 32]) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, code.as_bytes());
    let tag = hmac::sign(&key, fingerprint);
    let mut out = [0; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

/// Parses a fingerprint as [`format_fingerprint`] prints it (spaces and colons ignored,
/// any case).
pub fn parse_fingerprint(s: &str) -> Option<[u8; 32]> {
    let hex: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// SHA-256 of a token, as stored.
pub fn token_hash(token: &str) -> [u8; 32] {
    token_hash_bytes(token.as_bytes())
}

/// SHA-256.
pub fn token_hash_bytes(data: &[u8]) -> [u8; 32] {
    let d = digest::digest(&digest::SHA256, data);
    let mut out = [0; 32];
    out.copy_from_slice(d.as_ref());
    out
}

/// A fingerprint as people compare it: uppercase hex in groups of four
/// (`AB12 CD34 …`, ADR 0037).
pub fn format_fingerprint(fp: &[u8; 32]) -> String {
    let hex = hex(fp).to_ascii_uppercase();
    hex.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compares two byte strings without an early exit (the length is not secret).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn random<const N: usize>(rng: &SystemRandom) -> [u8; N] {
    let mut b = [0; N];
    rng.fill(&mut b)
        .expect("the system random generator is available");
    b
}

/// Issued codes, the failure counter and the lock.
pub struct Pairing {
    rng: SystemRandom,
    codes: Vec<Code>,
    fails: u32,
    locked_until_ms: u64,
}

impl Default for Pairing {
    fn default() -> Self {
        Self::new()
    }
}

impl Pairing {
    pub fn new() -> Self {
        Self {
            rng: SystemRandom::new(),
            codes: Vec::new(),
            fails: 0,
            locked_until_ms: 0,
        }
    }

    /// A new single-use code for a device with `role`.
    pub fn issue(&mut self, role: Role, now_ms: u64) -> Code {
        self.codes
            .retain(|c| c.expires_ms.saturating_add(KEEP_EXPIRED_MS) > now_ms);
        let code = loop {
            // rejection sampling: every 6-digit value is equally likely
            let n = u32::from_le_bytes(random(&self.rng));
            if n < u32::MAX - u32::MAX % 1_000_000 {
                let code: Box<str> = format!("{:06}", n % 1_000_000).into();
                if !self.codes.iter().any(|c| c.code == code) {
                    break code;
                }
            }
        };
        let c = Code {
            code,
            role,
            expires_ms: now_ms + CODE_TTL_MS,
        };
        self.codes.push(c.clone());
        c
    }

    fn fail(&mut self, e: PairError, now_ms: u64) -> PairError {
        self.fails += 1;
        if self.fails >= PAIR_MAX_FAILS {
            self.fails = 0;
            self.locked_until_ms = now_ms + PAIR_LOCK_MS;
            tracing::warn!("too many failed pairing attempts; pairing locked for a minute");
        }
        e
    }

    /// Checks a pairing request against the issued codes. `cert_fp` is, for a native
    /// client, the fingerprint of the certificate this connection was served with (all
    /// zeros over plain HTTP): `fp_proof` is required and must match it (ADR 0037,
    /// review M10). `None` is the browser's pairing form, which cannot see the
    /// certificate and sends no proof.
    pub fn redeem(
        &mut self,
        req: &PairRequest,
        cert_fp: Option<&[u8; 32]>,
        now_ms: u64,
    ) -> Result<(Token, Role), PairError> {
        if now_ms < self.locked_until_ms {
            return Err(PairError::Locked {
                until_ms: self.locked_until_ms,
            });
        }
        // constant-time over the code bytes; the position is not secret
        let found = self
            .codes
            .iter()
            .position(|c| ct_eq(c.code.as_bytes(), req.code.as_bytes()));
        let Some(i) = found else {
            return Err(self.fail(PairError::Wrong, now_ms));
        };
        if now_ms > self.codes[i].expires_ms {
            return Err(self.fail(PairError::Expired, now_ms));
        }
        if let Some(cert_fp) = cert_fp {
            let key = hmac::Key::new(hmac::HMAC_SHA256, self.codes[i].code.as_bytes());
            let proven = req
                .fp_proof
                .is_some_and(|proof| hmac::verify(&key, cert_fp, &proof).is_ok());
            if !proven {
                return Err(self.fail(PairError::FingerprintMismatch, now_ms));
            }
        }
        let code = self.codes.swap_remove(i);
        self.fails = 0;
        let token = Token(hex(&random::<32>(&self.rng)).into());
        Ok((token, code.role))
    }
}
