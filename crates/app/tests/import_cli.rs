//! `floorlight import` on a headless machine (P3.1.6).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MINIMAL: &str = include_str!("../../../examples/houses/minimal.ron");

struct Home {
    root: PathBuf,
}

impl Home {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("fl-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn config(&self) -> PathBuf {
        self.root.join(".config").join("floorlight")
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_floorlight"))
            .args(args)
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join(".config"))
            .env("XDG_CACHE_HOME", self.root.join(".cache"))
            .env("XDG_DATA_HOME", self.root.join(".local/share"))
            .env_remove("FLOORLIGHT_CREDENTIALS")
            .output()
            .unwrap()
    }

    fn file(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.root.join(name);
        std::fs::write(&p, body).unwrap();
        p
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn bundle(path: &Path, entries: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in entries {
        z.start_file(*name, opts).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_ron_file_is_imported() {
    let home = Home::new("ron");
    let src = home.file("My Home.ron", MINIMAL.as_bytes());
    let o = home.run(&["import", src.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o));
    let out = home.config().join("houses").join("my-home.ron");
    assert_eq!(std::fs::read_to_string(out).unwrap(), MINIMAL);
}

#[test]
fn an_invalid_ron_file_fails_with_a_message() {
    let home = Home::new("bad");
    let src = home.file("broken.ron", b"(schema: 1, nope");
    let o = home.run(&["import", src.to_str().unwrap()]);
    assert!(!o.status.success());
    assert!(text(&o).contains("not a valid house"), "{}", text(&o));
    assert!(!home.config().join("houses").join("broken.ron").exists());
}

#[test]
fn a_bundle_without_with_secrets_skips_credentials() {
    let home = Home::new("bundle");
    let src = home.root.join("backup.floorlight");
    bundle(
        &src,
        &[
            ("manifest.toml", b"format = 1\napp = \"0.1.0\"\n"),
            (
                "config.toml",
                b"language = \"de\"\nha_url = \"ws://ha:8123/api/websocket\"\n",
            ),
            ("houses/home.ron", MINIMAL.as_bytes()),
            ("themes/dark.toml", b"name = \"dark\"\n"),
            (
                "credentials.toml",
                b"[home_assistant]\ntoken = \"secret\"\n",
            ),
        ],
    );
    let o = home.run(&["import", src.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).to_lowercase().contains("credentials skipped"),
        "{}",
        text(&o)
    );
    let cfg = home.config();
    assert!(
        !cfg.join("credentials.toml").exists(),
        "no secrets without the flag"
    );
    assert!(cfg.join("houses").join("home.ron").exists());
    assert!(cfg.join("themes").join("dark.toml").exists());
    // hub-wide keys went to hub.toml
    let hub = std::fs::read_to_string(cfg.join("hub.toml")).unwrap();
    assert!(hub.contains("ha_url"), "{hub}");

    // with the flag the credentials arrive, private
    let home2 = Home::new("bundle-secrets");
    let o = home2.run(&["import", src.to_str().unwrap(), "--with-secrets"]);
    assert!(o.status.success(), "{}", text(&o));
    let creds = home2.config().join("credentials.toml");
    assert!(std::fs::read_to_string(&creds).unwrap().contains("secret"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&creds).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn a_zip_slip_entry_is_refused() {
    let home = Home::new("slip");
    let src = home.root.join("evil.floorlight");
    bundle(
        &src,
        &[("manifest.toml", b"format = 1\n"), ("../x", b"owned")],
    );
    let o = home.run(&["import", src.to_str().unwrap()]);
    assert!(!o.status.success());
    assert!(text(&o).contains("unsafe path"), "{}", text(&o));
    assert!(!home.root.join("x").exists() && !home.config().join("x").exists());
}

#[test]
fn a_running_hub_blocks_the_import() {
    let home = Home::new("locked");
    let hub_dir = home.config().join("hub");
    let _held = floorlight_app::import::hold_hub_lock(&hub_dir).unwrap();
    let src = home.file("home.ron", MINIMAL.as_bytes());
    let o = home.run(&["import", src.to_str().unwrap()]);
    assert!(!o.status.success());
    let t = text(&o);
    // review N4: any core host (standalone too) holds the lock, and the message says so
    assert!(
        t.contains("standalone or hub") && t.contains("stop it first"),
        "{t}"
    );
}
