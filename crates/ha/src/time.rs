//! ISO 8601 for HA requests, by hand (no time crate; P4.4.2).

/// `unix_s` as `YYYY-MM-DDTHH:MM:SS+00:00` (civil from days, Howard Hinnant).
pub fn iso8601_utc(unix_s: i64) -> String {
    let days = unix_s.div_euclid(86_400);
    let secs = unix_s.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::parse_iso8601;

    #[test]
    fn iso_dates() {
        assert_eq!(iso8601_utc(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(iso8601_utc(1_709_164_800), "2024-02-29T00:00:00+00:00");
        assert_eq!(iso8601_utc(1_795_953_600), "2026-11-29T12:00:00+00:00");
        for t in [0, 951_782_400, 1_709_164_800, 1_795_953_661] {
            assert_eq!(parse_iso8601(&iso8601_utc(t)), Some(t as f64));
        }
    }
}
