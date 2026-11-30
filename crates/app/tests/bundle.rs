//! `.floorlight` bundles: export, preview and apply (phase 6 plan, Task 6.1.2).

use std::path::{Path, PathBuf};

use floorlight_app::bundle::{self, BundleError};
use floorlight_app::import::ImportTargets;

struct Root {
    dir: PathBuf,
}

impl Root {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fl-bundle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("config/houses")).unwrap();
        Self { dir }
    }
    fn config(&self) -> PathBuf {
        self.dir.join("config")
    }
    fn houses(&self) -> PathBuf {
        self.config().join("houses")
    }
    fn hub_dir(&self) -> PathBuf {
        self.config().join("hub")
    }
    fn credentials(&self) -> PathBuf {
        self.config().join("credentials.toml")
    }
    fn hub_toml(&self) -> PathBuf {
        self.config().join("hub.toml")
    }
    fn targets(&self) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
        (
            self.houses(),
            self.config(),
            self.hub_dir(),
            self.credentials(),
            self.hub_toml(),
        )
    }
}

fn with<R>(r: &Root, f: impl FnOnce(&ImportTargets<'_>) -> R) -> R {
    let (h, c, d, cr, ht) = r.targets();
    f(&ImportTargets {
        houses_dir: &h,
        config_dir: &c,
        hub_dir: &d,
        credentials: &cr,
        hub_toml: &ht,
    })
}

const HOUSE: &str = include_str!("../../../examples/houses/minimal.ron");

fn private(path: &Path, text: &str) {
    floorlight_hub::store::write_private(path, text.as_bytes()).unwrap();
}

/// A setup with two houses, a user theme, both config files and credentials.
fn filled(name: &str) -> Root {
    let r = Root::new(name);
    std::fs::write(r.houses().join("home.ron"), HOUSE).unwrap();
    std::fs::write(
        r.houses().join("cabin.ron"),
        HOUSE.replace("Minimal", "Cabin"),
    )
    .unwrap();
    std::fs::create_dir_all(r.config().join("themes")).unwrap();
    std::fs::write(
        r.config().join("themes/ocean.toml"),
        "name = \"Ocean\"\n[colors]\naccent = \"#00aaff\"\n",
    )
    .unwrap();
    private(
        &r.config().join("config.toml"),
        "[viewer]\nquality = \"low\"\n",
    );
    private(&r.hub_toml(), "theme = \"auto\"\nport = 7421\n");
    private(
        &r.credentials(),
        "[home_assistant]\ntoken = \"placeholder-token\"\n",
    );
    r
}

fn read(p: PathBuf) -> Vec<u8> {
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn round_trip_is_lossless() {
    let src = filled("rt-src");
    let bytes = with(&src, |t| bundle::export(t, true, 1_796_000_000)).unwrap();
    let b = bundle::read(&bytes).unwrap();
    assert_eq!(b.manifest.format, 1);
    assert_eq!(b.manifest.app_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(b.manifest.created, "2026-11-30T00:53:20Z");
    let dst = Root::new("rt-dst");
    with(&dst, |t| bundle::apply(&b, true, t, 1_796_000_000)).unwrap();
    for rel in [
        "houses/home.ron",
        "houses/cabin.ron",
        "themes/ocean.toml",
        "config.toml",
        "hub.toml",
        "credentials.toml",
    ] {
        assert_eq!(
            read(dst.config().join(rel)),
            read(src.config().join(rel)),
            "{rel}"
        );
    }
}

#[test]
fn export_without_secrets_has_no_credentials() {
    let src = filled("nosec");
    let bytes = with(&src, |t| bundle::export(t, false, 0)).unwrap();
    let b = bundle::read(&bytes).unwrap();
    assert!(!b.has_credentials());
    let dst = Root::new("nosec-dst");
    let d = with(&dst, |t| bundle::diff(&b, t));
    assert!(!d.has_credentials);
}

#[test]
fn credentials_need_the_tick_on_import() {
    let src = filled("tick");
    let b = bundle::read(&with(&src, |t| bundle::export(t, true, 0)).unwrap()).unwrap();
    let dst = Root::new("tick-dst");
    let notes = with(&dst, |t| bundle::apply(&b, false, t, 0)).unwrap();
    assert!(!dst.credentials().exists());
    assert!(
        notes
            .iter()
            .any(|n| &*n.key == "bundle-note-credentials-skipped"),
        "{notes:?}"
    );
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn newer_format_is_refused() {
    let z = zip_of(&[("manifest.toml", b"format = 2\napp_version = \"9.0.0\"\n")]);
    assert_eq!(bundle::read(&z).unwrap_err(), BundleError::NewerFormat(2));
}

#[test]
fn bad_bundles_are_refused() {
    assert_eq!(bundle::read(b"not a zip").unwrap_err(), BundleError::NotZip);
    assert_eq!(
        bundle::read(&zip_of(&[("config.toml", b"")])).unwrap_err(),
        BundleError::NoManifest
    );
    let slip = zip_of(&[
        ("manifest.toml", b"format = 1\n"),
        ("../evil.ron", HOUSE.as_bytes()),
    ]);
    assert!(matches!(
        bundle::read(&slip),
        Err(BundleError::PathEscape(_))
    ));
}

#[test]
fn diff_lists_new_houses_and_config_changes() {
    let src = filled("diff-src");
    let b = bundle::read(&with(&src, |t| bundle::export(t, false, 0)).unwrap()).unwrap();
    let dst = Root::new("diff-dst");
    std::fs::create_dir_all(dst.config().join("themes")).unwrap();
    std::fs::write(dst.config().join("themes/ocean.toml"), "name = \"Ocean\"\n").unwrap();
    private(&dst.hub_toml(), "theme = \"dark\"\nport = 7421\n");
    let d = with(&dst, |t| bundle::diff(&b, t));
    let mut houses: Vec<_> = d.houses_new.iter().map(|h| h.to_string()).collect();
    houses.sort();
    assert_eq!(houses, ["cabin.ron", "home.ron"]);
    assert_eq!(&*d.themes_kept[0], "ocean.toml");
    assert!(
        d.config_changes.iter().any(|c| c.contains("theme")),
        "{:?}",
        d.config_changes
    );
    assert!(
        !d.config_changes.iter().any(|c| c.contains("port")),
        "{:?}",
        d.config_changes
    );
}

#[test]
fn cli_import_matches_in_app_apply() {
    let src = filled("cli-src");
    let bytes = with(&src, |t| bundle::export(t, false, 0)).unwrap();
    let file = src.dir.join("setup.floorlight");
    std::fs::write(&file, &bytes).unwrap();
    let dst = Root::new("cli-dst");
    let report = with(&dst, |t| {
        floorlight_app::import::import_cli(&file, false, t)
    })
    .unwrap();
    assert!(
        report
            .iter()
            .any(|l| l.to_lowercase().contains("house imported")),
        "{report:?}"
    );
    assert_eq!(read(dst.houses().join("home.ron")), HOUSE.as_bytes());
    assert_eq!(read(dst.hub_toml()), read(src.hub_toml()));
}

/// Phase 6 review M6: themes in a bundle are checked like an in-app import, before the
/// first write.
#[test]
fn bundle_themes_are_validated_before_any_write() {
    let manifest: &[u8] = b"format = 1\napp_version = \"1.0.0\"\ncreated = \"x\"\n";
    for theme in [
        &b"name = \"Blueprint dark\"\n"[..],
        &b"name = \"Bad\"\n[colors]\nwall = \"#zz0000\"\n"[..],
    ] {
        let z = zip_of(&[
            ("manifest.toml", manifest),
            ("houses/home.ron", HOUSE.as_bytes()),
            ("themes/bad.toml", theme),
        ]);
        let b = bundle::read(&z).unwrap();
        let dst = Root::new("bad-theme");
        let e = with(&dst, |t| bundle::apply(&b, false, t, 0)).unwrap_err();
        assert_eq!(&*e.key, "bundle-error-invalid-file");
        assert!(!dst.houses().join("home.ron").exists(), "nothing written");
    }
}
