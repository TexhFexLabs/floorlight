//! The in-app file browser of the kiosk (P2.4.2): lists only what lies inside its roots
//! (`/media`, `/run/media`), never follows a link out of them.

use std::path::{Path, PathBuf};

/// Roots of the kiosk file browser (USB sticks).
pub const KIOSK_ROOTS: [&str; 2] = ["/media", "/run/media"];

/// One listed entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// A directory browser confined to its roots.
#[derive(Clone, Debug)]
pub struct FileBrowser {
    /// Canonical roots that exist.
    roots: Vec<PathBuf>,
    extensions: Vec<String>,
    /// The listed directory; `None` lists the roots.
    cwd: Option<PathBuf>,
    /// The current directory's entries, read once per visit.
    cached: Option<Vec<Entry>>,
}

impl FileBrowser {
    pub fn new(roots: Vec<PathBuf>, extensions: &[&str]) -> Self {
        let roots = roots
            .into_iter()
            .filter_map(|r| r.canonicalize().ok())
            .filter(|r| r.is_dir())
            .collect();
        Self {
            roots,
            extensions: extensions.iter().map(|e| e.to_lowercase()).collect(),
            cwd: None,
            cached: None,
        }
    }

    /// The canonical path if it lies inside a root.
    fn inside(&self, p: &Path) -> Option<PathBuf> {
        let c = p.canonicalize().ok()?;
        self.roots.iter().any(|r| c.starts_with(r)).then_some(c)
    }

    /// The current directory's subdirectories and matching files, directories first. With
    /// a single root, its content is listed directly.
    pub fn entries(&self) -> Vec<Entry> {
        let dir = match (&self.cwd, self.roots.as_slice()) {
            (Some(d), _) => d.clone(),
            (None, [only]) => only.clone(),
            (None, roots) => {
                return roots
                    .iter()
                    .map(|r| Entry {
                        name: r.display().to_string(),
                        path: r.clone(),
                        is_dir: true,
                    })
                    .collect();
            }
        };
        let Ok(read) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<Entry> = read
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = e.path();
                // follows links, then refuses anything outside the roots
                let real = self.inside(&path)?;
                let is_dir = real.is_dir();
                let name = e.file_name().to_string_lossy().into_owned();
                let ext_ok = path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| self.extensions.contains(&x.to_lowercase()));
                (!name.starts_with('.') && (is_dir || ext_ok)).then_some(Entry {
                    name,
                    path: real,
                    is_dir,
                })
            })
            .collect();
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        out
    }

    /// [`Self::entries`], read once per directory visit.
    pub fn listing(&mut self) -> &[Entry] {
        if self.cached.is_none() {
            self.cached = Some(self.entries());
        }
        self.cached.as_deref().unwrap_or_default()
    }

    /// Opens a directory inside the roots; returns whether it did.
    pub fn enter(&mut self, dir: &Path) -> bool {
        match self.inside(dir).filter(|d| d.is_dir()) {
            Some(d) => {
                self.cwd = Some(d);
                self.cached = None;
                true
            }
            None => false,
        }
    }

    /// One level up, never above a root; returns whether it moved.
    pub fn up(&mut self) -> bool {
        let Some(cwd) = &self.cwd else {
            return false;
        };
        if self.roots.contains(cwd) {
            let multi = self.roots.len() > 1;
            if multi {
                self.cwd = None;
                self.cached = None;
            }
            return multi;
        }
        self.cwd = cwd.parent().and_then(|p| self.inside(p));
        self.cached = None;
        true
    }

    /// The browser window; returns the chosen file.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &floorlight_ui::I18n,
        open: &mut bool,
    ) -> Option<PathBuf> {
        let mut chosen = None;
        let mut go: Option<PathBuf> = None;
        let mut up = false;
        egui::Window::new(i18n.t("import-title"))
            .open(open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                if ui
                    .add(egui::Button::new("⬆").min_size(egui::vec2(48.0, 40.0)))
                    .clicked()
                {
                    up = true;
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        let entries = self.listing().to_vec();
                        if entries.is_empty() {
                            ui.label(i18n.t("import-empty"));
                        }
                        for e in entries {
                            let label = if e.is_dir {
                                format!("📁 {}", e.name)
                            } else {
                                e.name.clone()
                            };
                            if ui
                                .add(egui::Button::new(label).min_size(egui::vec2(280.0, 40.0)))
                                .clicked()
                            {
                                if e.is_dir {
                                    go = Some(e.path);
                                } else {
                                    chosen = Some(e.path);
                                }
                            }
                        }
                    });
            });
        if up {
            self.up();
        }
        if let Some(d) = go {
            self.enter(&d);
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("floorlight-fb-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn filters_extensions_and_sorts_dirs_first() {
        let root = tempdir("filter");
        std::fs::create_dir(root.join("usb")).unwrap();
        std::fs::write(root.join("house.SH3"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        let fb = FileBrowser::new(vec![root.clone()], &["sh3"]);
        let names: Vec<String> = fb.entries().iter().map(|e| e.name.clone()).collect();
        assert_eq!(names, ["usb", "house.SH3"]);
    }

    #[cfg(unix)]
    #[test]
    fn stays_inside_roots() {
        let root = tempdir("roots");
        std::fs::create_dir(root.join("stick")).unwrap();
        std::os::unix::fs::symlink("/etc", root.join("escape")).unwrap();
        let mut fb = FileBrowser::new(vec![root.clone()], &["sh3"]);
        let names: Vec<String> = fb.entries().iter().map(|e| e.name.clone()).collect();
        assert_eq!(names, ["stick"], "a link out of the roots is not listed");
        assert!(!fb.enter(&root.join("escape")), "and cannot be entered");
        assert!(!fb.enter(Path::new("/tmp")), "nothing outside the roots");
        assert!(fb.enter(&root.join("stick")));
        assert!(fb.up());
        assert!(!fb.up(), "the root is the top");
        // missing roots are simply left out
        let fb = FileBrowser::new(
            vec![PathBuf::from("/nonexistent-floorlight-root")],
            &["sh3"],
        );
        assert!(fb.entries().is_empty());
    }

    /// Phase 2 review M8: the window reads the directory once per visit, not every frame.
    #[test]
    fn listing_is_cached_until_the_directory_changes() {
        let root = tempdir("cache");
        std::fs::create_dir(root.join("a")).unwrap();
        let mut fb = FileBrowser::new(vec![root.clone()], &["sh3"]);
        assert_eq!(fb.listing().len(), 1);
        std::fs::write(root.join("new.sh3"), b"x").unwrap();
        assert_eq!(fb.listing().len(), 1, "cached");
        assert!(fb.enter(&root.join("a")));
        assert!(fb.up());
        assert_eq!(fb.listing().len(), 2, "re-read after moving");
    }
}
