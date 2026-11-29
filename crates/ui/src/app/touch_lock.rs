//! The touch editor's lock (P2.2.9, ADR 0015): it locks itself after 2 minutes without
//! input, and wrong PINs back off. The PIN hash itself is the host's (`Host::check_pin`).

/// Idle time after which the touch editor locks again.
pub const TOUCH_LOCK_MS: u64 = 120_000;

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
    /// Unlocks if `check` says the PIN is right; returns whether it did.
    pub fn unlock(&mut self, now_ms: u64, check: impl FnOnce() -> bool) -> bool {
        self.try_unlock(now_ms, check) == Unlock::Ok
    }

    /// Checks a PIN; after [`MAX_ATTEMPTS`] wrong ones every entry waits [`BACKOFF_MS`]
    /// from the last wrong one. `check` (the host's hash comparison) is not called while
    /// the pad waits.
    pub fn try_unlock(&mut self, now_ms: u64, check: impl FnOnce() -> bool) -> Unlock {
        if now_ms < self.blocked_until_ms {
            return Unlock::Wait {
                until_ms: self.blocked_until_ms,
            };
        }
        if check() {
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

    const PIN: &str = "2468";

    #[test]
    fn locks_after_two_minutes_idle() {
        let mut lock = TouchLock::default();
        assert!(!lock.is_unlocked(0));
        assert!(!lock.unlock(0, || "0000" == PIN));
        assert!(lock.unlock(0, || "2468" == PIN));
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
        let mut lock = TouchLock::default();
        for i in 0..MAX_ATTEMPTS {
            assert_eq!(lock.try_unlock(i as u64, || "0000" == PIN), Unlock::Wrong);
        }
        // even the right PIN waits now
        assert_eq!(
            lock.try_unlock(10, || "2468" == PIN),
            Unlock::Wait {
                until_ms: 4 + BACKOFF_MS
            }
        );
        assert!(!lock.is_unlocked(10));
        assert_eq!(
            lock.try_unlock(4 + BACKOFF_MS, || "2468" == PIN),
            Unlock::Ok
        );
        assert!(lock.is_unlocked(4 + BACKOFF_MS));
    }

    /// The host's PIN check (a hash) is not even run while the pad waits.
    #[test]
    fn a_waiting_pad_does_not_check() {
        let mut lock = TouchLock::default();
        for i in 0..MAX_ATTEMPTS {
            lock.try_unlock(i as u64, || false);
        }
        let mut called = false;
        let r = lock.try_unlock(10, || {
            called = true;
            true
        });
        assert!(matches!(r, Unlock::Wait { .. }));
        assert!(!called);
    }
}
