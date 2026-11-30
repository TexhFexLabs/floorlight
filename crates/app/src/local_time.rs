//! The local time of day for the kiosk's night window (P6.3.2). The standard library has no
//! time zones: the offset comes from `date +%z` once an hour (so daylight saving changes
//! within an hour); without `date` it is UTC.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// `+0130` → 5400, `-0800` → -28800.
pub fn parse_offset(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, digits) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h: i64 = digits[..2].parse().ok()?;
    let m: i64 = digits[2..].parse().ok()?;
    (h < 24 && m < 60).then_some(sign * (h * 3600 + m * 60))
}

fn query_offset() -> i64 {
    std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| parse_offset(&s))
        .unwrap_or(0)
}

static CACHE: Mutex<Option<(Instant, i64)>> = Mutex::new(None);

/// The local UTC offset in seconds, refreshed hourly.
pub fn offset_s() -> i64 {
    let mut c = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match *c {
        Some((at, off)) if at.elapsed() < Duration::from_secs(3600) => off,
        _ => {
            let off = query_offset();
            *c = Some((Instant::now(), off));
            off
        }
    }
}

/// Milliseconds after local midnight for Unix ms `unix_ms`.
pub fn day_ms(unix_ms: u64, offset_s: i64) -> u64 {
    let local = unix_ms as i64 + offset_s * 1000;
    local.rem_euclid(86_400_000) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        assert_eq!(parse_offset("+0100\n"), Some(3600));
        assert_eq!(parse_offset("-0830"), Some(-30_600));
        assert_eq!(parse_offset("0100"), None);
        assert_eq!(parse_offset("+01"), None);
    }

    #[test]
    fn day_ms_wraps() {
        // 23:30 UTC at +0100 is 00:30 local
        assert_eq!(day_ms(23 * 3_600_000 + 30 * 60_000, 3600), 30 * 60_000);
        // 00:30 UTC at -0100 is 23:30 local the day before
        assert_eq!(day_ms(30 * 60_000, -3600), 23 * 3_600_000 + 30 * 60_000);
    }
}
