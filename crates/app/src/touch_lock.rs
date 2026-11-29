//! The PIN lock of the touch editor (P2.2.9, ADR 0015): a 4–8 digit PIN, stored as a
//! salted SHA-256 hash; the editor locks itself after 2 minutes without input.

/// Idle time after which the touch editor locks again.
pub const TOUCH_LOCK_MS: u64 = 120_000;

use std::fmt;
use std::str::FromStr;

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};

const SALT_LEN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinError {
    /// Not 4–8 ASCII digits.
    Format,
    /// The system random generator failed.
    Random,
    /// The stored hash cannot be read.
    Stored,
}

impl fmt::Display for PinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Format => "the PIN must be 4 to 8 digits",
            Self::Random => "the system random generator failed",
            Self::Stored => "the stored PIN hash is not readable",
        })
    }
}

impl std::error::Error for PinError {}

/// A salted SHA-256 hash of a PIN; stored as `sha256$<salt hex>$<hash hex>`.
#[derive(Clone, PartialEq, Eq)]
pub struct PinHash {
    salt: Vec<u8>,
    hash: Vec<u8>,
}

impl fmt::Debug for PinHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PinHash(..)")
    }
}

fn hash(salt: &[u8], pin: &str) -> Vec<u8> {
    let mut input = salt.to_vec();
    input.extend_from_slice(pin.as_bytes());
    digest(&SHA256, &input).as_ref().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

impl PinHash {
    /// Hashes a new PIN with a fresh 16-byte salt.
    pub fn new(pin: &str) -> Result<Self, PinError> {
        if !(4..=8).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PinError::Format);
        }
        let mut salt = vec![0u8; SALT_LEN];
        SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| PinError::Random)?;
        let hash = hash(&salt, pin);
        Ok(Self { salt, hash })
    }

    /// Whether `pin` matches (constant time in the hash comparison).
    pub fn verify(&self, pin: &str) -> bool {
        let got = hash(&self.salt, pin);
        got.len() == self.hash.len()
            && got
                .iter()
                .zip(&self.hash)
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0
    }
}

impl fmt::Display for PinHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256${}${}", hex(&self.salt), hex(&self.hash))
    }
}

impl FromStr for PinHash {
    type Err = PinError;

    fn from_str(s: &str) -> Result<Self, PinError> {
        let mut parts = s.split('$');
        let (Some("sha256"), Some(salt), Some(hash), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(PinError::Stored);
        };
        let salt = unhex(salt)
            .filter(|s| !s.is_empty())
            .ok_or(PinError::Stored)?;
        let hash = unhex(hash)
            .filter(|h| !h.is_empty())
            .ok_or(PinError::Stored)?;
        Ok(Self { salt, hash })
    }
}

/// Wrong PINs in a row before the pad waits.
pub const MAX_ATTEMPTS: u32 = 5;
/// How long the pad waits after too many wrong PINs.
pub const BACKOFF_MS: u64 = 60_000;

/// The result of a PIN entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlock {
    Ok,
    Wrong,
    /// Too many wrong PINs: try again at this time.
    Wait {
        until_ms: u64,
    },
}

/// Whether the touch editor is unlocked, and until when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchLock {
    last_input_ms: Option<u64>,
    wrong: u32,
    blocked_until_ms: u64,
}

impl TouchLock {
    /// Unlocks with the right PIN; returns whether it did.
    pub fn unlock(&mut self, hash: &PinHash, pin: &str, now_ms: u64) -> bool {
        self.try_unlock(hash, pin, now_ms) == Unlock::Ok
    }

    /// Checks a PIN; after [`MAX_ATTEMPTS`] wrong ones every entry waits [`BACKOFF_MS`]
    /// from the last wrong one.
    pub fn try_unlock(&mut self, hash: &PinHash, pin: &str, now_ms: u64) -> Unlock {
        if now_ms < self.blocked_until_ms {
            return Unlock::Wait {
                until_ms: self.blocked_until_ms,
            };
        }
        if hash.verify(pin) {
            self.wrong = 0;
            self.last_input_ms = Some(now_ms);
            return Unlock::Ok;
        }
        self.wrong += 1;
        if self.wrong >= MAX_ATTEMPTS {
            self.wrong = 0;
            self.blocked_until_ms = now_ms + BACKOFF_MS;
        }
        Unlock::Wrong
    }

    /// Any input while unlocked keeps it unlocked.
    pub fn on_input(&mut self, now_ms: u64) {
        if self.last_input_ms.is_some() {
            self.last_input_ms = Some(now_ms);
        }
    }

    pub fn is_unlocked(&self, now_ms: u64) -> bool {
        self.last_input_ms
            .is_some_and(|t| now_ms < t + TOUCH_LOCK_MS)
    }

    /// When it locks by itself (the shell wakes up for it).
    pub fn next_lock_ms(&self) -> Option<u64> {
        self.last_input_ms.map(|t| t + TOUCH_LOCK_MS)
    }

    pub fn lock(&mut self) {
        self.last_input_ms = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_format() {
        for bad in ["123", "123456789", "12a4", "", "12 34"] {
            assert_eq!(PinHash::new(bad).unwrap_err(), PinError::Format, "{bad:?}");
        }
        for ok in ["1234", "12345678"] {
            assert!(PinHash::new(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn verify_roundtrip() {
        let h = PinHash::new("2468").unwrap();
        assert!(h.verify("2468"));
        assert!(!h.verify("2469"));
        assert!(!h.verify(""));
    }

    #[test]
    fn different_salts_differ() {
        let (a, b) = (PinHash::new("2468").unwrap(), PinHash::new("2468").unwrap());
        assert_ne!(a.to_string(), b.to_string(), "a fresh salt every time");
        assert!(a.verify("2468") && b.verify("2468"));
    }

    #[test]
    fn config_string_roundtrip() {
        let h = PinHash::new("1357").unwrap();
        let s = h.to_string();
        // exactly `sha256$<16-byte salt hex>$<32-byte hash hex>`: nothing else (no PIN) is
        // stored. (Checking `!s.contains("1357")` was flaky: random hex can contain it.)
        let parts: Vec<&str> = s.split('$').collect();
        assert_eq!(parts.len(), 3, "{s}");
        assert_eq!(parts[0], "sha256");
        assert_eq!((parts[1].len(), parts[2].len()), (32, 64), "{s}");
        assert!(
            parts[1..]
                .iter()
                .all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
        );
        let back: PinHash = s.parse().unwrap();
        assert!(back.verify("1357"));
        assert!("sha256$zz$00".parse::<PinHash>().is_err());
        assert!("md5$00$00".parse::<PinHash>().is_err());
    }

    #[test]
    fn locks_after_two_minutes_idle() {
        let h = PinHash::new("2468").unwrap();
        let mut lock = TouchLock::default();
        assert!(!lock.is_unlocked(0));
        assert!(!lock.unlock(&h, "0000", 0));
        assert!(lock.unlock(&h, "2468", 0));
        lock.on_input(60_000);
        assert!(lock.is_unlocked(179_999));
        assert_eq!(lock.next_lock_ms(), Some(180_000));
        assert!(!lock.is_unlocked(180_000));
        lock.lock();
        assert_eq!(lock.next_lock_ms(), None);
    }

    /// Phase 2 review M2: after 5 wrong PINs the pad waits 60 s, so 10⁴ PINs cannot be
    /// tried quickly.
    #[test]
    fn wrong_pins_back_off() {
        let h = PinHash::new("2468").unwrap();
        let mut lock = TouchLock::default();
        for i in 0..MAX_ATTEMPTS {
            assert_eq!(lock.try_unlock(&h, "0000", i as u64), Unlock::Wrong);
        }
        // even the right PIN waits now
        assert_eq!(
            lock.try_unlock(&h, "2468", 10),
            Unlock::Wait {
                until_ms: 4 + BACKOFF_MS
            }
        );
        assert!(!lock.is_unlocked(10));
        assert_eq!(lock.try_unlock(&h, "2468", 4 + BACKOFF_MS), Unlock::Ok);
        assert!(lock.is_unlocked(4 + BACKOFF_MS));
    }
}
