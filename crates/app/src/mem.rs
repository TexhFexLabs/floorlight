//! Resident set size of this process, without a `libc` dependency (ADR 0031 addendum 1).
//!
//! - Linux: `VmRSS` from `/proc/self/status` (in kB, so the page size does not matter;
//!   the Pi 5 kernel uses 16 KiB pages).
//! - macOS: `ps -o rss= -p <pid>` (kB). This spawns a process, so use [`RssSampler`] to call
//!   it at most once per second.
//! - elsewhere: `None`.

use std::time::{Duration, Instant};

/// Parses the `VmRSS:` line of `/proc/<pid>/status` into bytes.
pub fn parse_vm_rss(status: &str) -> Option<u64> {
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// Parses `ps -o rss=` output (kB) into bytes.
pub fn parse_ps_rss(out: &str) -> Option<u64> {
    out.trim().parse::<u64>().ok().map(|kb| kb * 1024)
}

/// Current RSS in bytes, or `None` on unsupported platforms or errors.
pub fn rss_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        parse_vm_rss(&std::fs::read_to_string("/proc/self/status").ok()?)
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        parse_ps_rss(std::str::from_utf8(&out.stdout).ok()?)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Parses `/proc/<pid>/stat` into user + system CPU time in milliseconds. Fields 14 and
/// 15 (`utime`, `stime`) are in `USER_HZ` ticks, which the Linux ABI fixes at 100 Hz.
pub fn parse_proc_stat_cpu_ms(stat: &str) -> Option<u64> {
    // the command name (field 2) may contain spaces; it ends at the last ')'
    let rest = &stat[stat.rfind(')')? + 2..];
    let mut f = rest.split_whitespace();
    // `rest` starts at field 3, so utime (14) is index 11
    let utime: u64 = f.nth(11)?.parse().ok()?;
    let stime: u64 = f.next()?.parse().ok()?;
    Some((utime + stime) * 10)
}

/// Parses `ps -o time=` output (`[[dd-]hh:]mm:ss[.ss]`) into milliseconds.
pub fn parse_ps_time_ms(out: &str) -> Option<u64> {
    let s = out.trim();
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, s),
    };
    let mut secs = 0.0f64;
    for part in rest.split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(((days as f64 * 86_400.0 + secs) * 1000.0).round() as u64)
}

/// User + system CPU time of this process in milliseconds, or `None` if unsupported.
/// On macOS this spawns `ps`; call it at the start and end of a measurement only.
pub fn cpu_time_ms() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        parse_proc_stat_cpu_ms(&std::fs::read_to_string("/proc/self/stat").ok()?)
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        parse_ps_time_ms(std::str::from_utf8(&out.stdout).ok()?)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Caches [`rss_bytes`] and refreshes it at most once per `interval`.
#[derive(Debug)]
pub struct RssSampler {
    interval: Duration,
    last: Option<(Instant, Option<u64>)>,
}

impl Default for RssSampler {
    fn default() -> Self {
        Self::new(Duration::from_secs(1))
    }
}

impl RssSampler {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
        }
    }

    pub fn sample(&mut self, now: Instant) -> Option<u64> {
        match self.last {
            Some((at, v)) if now.duration_since(at) < self.interval => v,
            _ => {
                let v = rss_bytes();
                self.last = Some((now, v));
                v
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_cpu() {
        let stat = "4242 (float light) S 1 4242 4242 0 -1 4194560 1234 0 0 0 150 25 0 0 20 0 3 0 99 1000 200";
        assert_eq!(parse_proc_stat_cpu_ms(stat), Some(1750));
        assert_eq!(parse_proc_stat_cpu_ms("garbage"), None);
    }

    #[test]
    fn ps_time() {
        assert_eq!(parse_ps_time_ms("0:00.14\n"), Some(140));
        assert_eq!(parse_ps_time_ms("1:02.50"), Some(62_500));
        assert_eq!(parse_ps_time_ms("1:00:00"), Some(3_600_000));
        assert_eq!(parse_ps_time_ms("2-00:00:01"), Some(172_801_000));
        assert_eq!(parse_ps_time_ms("x"), None);
    }

    #[test]
    fn own_cpu_time_is_readable() {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert!(cpu_time_ms().is_some());
    }

    #[test]
    fn parses_proc_status() {
        let status = "Name:\tfloorlight\nVmPeak:\t  20000 kB\nVmRSS:\t   12345 kB\nThreads:\t3\n";
        assert_eq!(parse_vm_rss(status), Some(12345 * 1024));
        assert_eq!(parse_vm_rss("Name: x\n"), None);
    }

    #[test]
    fn parses_ps_output() {
        assert_eq!(parse_ps_rss("  8192\n"), Some(8192 * 1024));
        assert_eq!(parse_ps_rss(""), None);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn rss_is_some_on_supported_os() {
        let rss = rss_bytes().expect("rss available");
        assert!(rss > 1024 * 1024 && rss < 64 * 1024 * 1024 * 1024, "{rss}");
    }

    #[test]
    fn sampler_caches_within_interval() {
        let mut s = RssSampler::new(Duration::from_secs(3600));
        let t0 = Instant::now();
        let a = s.sample(t0);
        let b = s.sample(t0 + Duration::from_secs(1));
        assert_eq!(a, b);
        assert!(s.last.is_some());
    }
}
