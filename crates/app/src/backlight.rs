//! The kiosk's screen power through sysfs (P6.3.2): the first writable
//! `/sys/class/backlight/*/brightness`. Without write access (see the udev rule in
//! `docs/guide/kiosk.md`) the shell dims with an overlay instead.

use std::path::{Path, PathBuf};

use floorlight_ui::kiosk::Power;

/// The sysfs directory of backlights.
pub const SYSFS: &str = "/sys/class/backlight";

#[derive(Debug)]
pub struct Backlight {
    brightness: PathBuf,
    max: u32,
    /// The brightness before dimming (restored on wake).
    saved: u32,
}

fn read_u32(p: &Path) -> Option<u32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// The first backlight under `root` whose `brightness` this process may write.
pub fn find(root: &Path) -> Option<Backlight> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter().find_map(|d| {
        let brightness = d.join("brightness");
        let max = read_u32(&d.join("max_brightness")).filter(|&m| m > 0)?;
        let now = read_u32(&brightness)?;
        // writable: open for writing without changing it
        std::fs::OpenOptions::new()
            .write(true)
            .open(&brightness)
            .ok()?;
        Some(Backlight {
            brightness,
            max,
            saved: if now == 0 { max } else { now },
        })
    })
}

impl Backlight {
    /// Active → the saved value, Dim → saved · `level` (at least 1), Off → 0.
    pub fn set(&mut self, p: Power, level: f32) -> std::io::Result<()> {
        if p != Power::Active
            && let Some(now) = read_u32(&self.brightness).filter(|&n| n > 0)
            && self.saved != now
            && p == Power::Dim
        {
            // the user changed the brightness while active: keep that as the bright value
            self.saved = now;
        }
        let v = match p {
            Power::Active => self.saved,
            Power::Dim => ((self.saved as f32 * level.clamp(0.0, 1.0)).round() as u32).max(1),
            Power::Off => 0,
        };
        std::fs::write(&self.brightness, v.min(self.max).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(name: &str, writable: bool) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fl-backlight-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let d = root.join("intel_backlight");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("max_brightness"), "1000\n").unwrap();
        std::fs::write(d.join("brightness"), "800\n").unwrap();
        if !writable {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(
                    d.join("brightness"),
                    std::fs::Permissions::from_mode(0o444),
                )
                .unwrap();
            }
        }
        root
    }

    fn value(root: &Path) -> u32 {
        read_u32(&root.join("intel_backlight/brightness")).unwrap()
    }

    #[test]
    fn dim_scales_off_is_zero_and_wake_restores() {
        let root = fake("cycle", true);
        let mut b = find(&root).expect("writable backlight");
        b.set(Power::Dim, 0.2).unwrap();
        assert_eq!(value(&root), 160);
        b.set(Power::Off, 0.2).unwrap();
        assert_eq!(value(&root), 0);
        b.set(Power::Active, 0.2).unwrap();
        assert_eq!(value(&root), 800);
    }

    #[test]
    fn read_only_backlight_is_skipped() {
        let root = fake("ro", false);
        // root may write anything; the check only means something as a normal user
        if std::fs::OpenOptions::new()
            .write(true)
            .open(root.join("intel_backlight/brightness"))
            .is_err()
        {
            assert!(find(&root).is_none());
        }
    }

    #[test]
    fn no_backlight_dir_is_none() {
        assert!(find(Path::new("/nonexistent/backlight")).is_none());
    }
}
