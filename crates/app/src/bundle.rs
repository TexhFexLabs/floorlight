//! `.floorlight` bundles (P6.1.2, SPEC §10.3): a zip with `manifest.toml` (format, app
//! version, created), `config.toml`, `hub.toml`, `houses/*.ron`, `themes/*.toml` and,
//! only when asked for, `credentials.toml`. Read fully into memory (bounded) and checked
//! before anything is written.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use floorlight_protocol::{BundleDiff, Notice};

use crate::import::ImportTargets;

/// The bundle format this version writes and reads (an integer major).
pub const BUNDLE_FORMAT: u32 = 1;
/// Per entry, as the CLI importer.
pub const MAX_ENTRY_BYTES: u64 = 64 << 20;
/// The whole bundle.
pub const MAX_BUNDLE_BYTES: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub format: u32,
    pub app_version: String,
    /// RFC 3339, UTC.
    pub created: String,
}

/// A checked bundle in memory.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub manifest: Manifest,
    /// Relative paths (only the known top-level names) and their bytes.
    entries: Vec<(PathBuf, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleError {
    NotZip,
    NoManifest,
    NewerFormat(u32),
    PathEscape(String),
    TooLarge(String),
    Invalid(String),
}

impl BundleError {
    /// The user's message (phase 6 review I5).
    pub fn notice(&self) -> Notice {
        match self {
            Self::NotZip => Notice::new("bundle-error-not-bundle"),
            Self::NoManifest => Notice::new("bundle-error-no-manifest"),
            Self::NewerFormat(v) => Notice::new("bundle-error-newer-format")
                .arg("format", v)
                .arg("supported", BUNDLE_FORMAT),
            Self::PathEscape(p) => Notice::new("bundle-error-unsafe-path").arg("file", p),
            Self::TooLarge(p) => Notice::new("bundle-error-too-large").arg("file", p),
            Self::Invalid(_) => Notice::new("bundle-error-invalid"),
        }
    }
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotZip => write!(f, "this is not a .floorlight bundle"),
            Self::NoManifest => write!(f, "the bundle has no manifest.toml"),
            Self::NewerFormat(v) => write!(
                f,
                "the bundle has format {v}; this version reads {BUNDLE_FORMAT} (update floorlight)"
            ),
            Self::PathEscape(p) => write!(f, "unsafe path in the bundle: {p}"),
            Self::TooLarge(p) => write!(f, "{p} is too large"),
            Self::Invalid(e) => write!(f, "{e}"),
        }
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` for Unix seconds (civil-from-days, no time crate).
pub fn rfc3339(unix_s: u64) -> String {
    let days = (unix_s / 86_400) as i64;
    let secs = unix_s % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

fn files_in(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext))
        .collect();
    v.sort();
    v
}

/// Writes a bundle of the setup at `from`. Credentials only with `with_secrets`.
pub fn export(
    from: &ImportTargets<'_>,
    with_secrets: bool,
    unix_s: u64,
) -> Result<Vec<u8>, String> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
        w.start_file(name, opts).map_err(|e| e.to_string())?;
        w.write_all(bytes).map_err(|e| e.to_string())
    };
    let manifest = format!(
        "format = {BUNDLE_FORMAT}\napp_version = \"{}\"\ncreated = \"{}\"\n",
        env!("CARGO_PKG_VERSION"),
        rfc3339(unix_s)
    );
    add("manifest.toml", manifest.as_bytes())?;
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let config = from.config_dir.join("config.toml");
    if config.exists() {
        add("config.toml", &read(&config)?)?;
    }
    if from.hub_toml.exists() {
        add("hub.toml", &read(from.hub_toml)?)?;
    }
    for p in files_in(from.houses_dir, "ron") {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        add(&format!("houses/{name}"), &read(&p)?)?;
    }
    // the houses' stored images (1.3 underlays), by their content id
    for p in files_in(&from.houses_dir.join("assets"), "png") {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        if name
            .strip_suffix(".png")
            .is_some_and(crate::assets::valid_id)
        {
            add(&format!("houses/assets/{name}"), &read(&p)?)?;
        }
    }
    for p in files_in(&from.config_dir.join("themes"), "toml") {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        add(&format!("themes/{name}"), &read(&p)?)?;
    }
    if with_secrets && from.credentials.exists() {
        // the secrets themselves, also when they live in the keyring (review I4)
        let creds = crate::credentials::portable_credentials(from.credentials)
            .map_err(|e| e.to_string())?;
        add("credentials.toml", &creds)?;
    }
    let cursor = w.finish().map_err(|e| e.to_string())?;
    Ok(cursor.into_inner())
}

/// Reads and checks a bundle: a zip, every path safe, every entry and the whole within
/// the limits, a manifest of a format this version reads.
pub fn read(bytes: &[u8]) -> Result<Bundle, BundleError> {
    if bytes.len() as u64 > MAX_BUNDLE_BYTES {
        return Err(BundleError::TooLarge("the bundle".into()));
    }
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| BundleError::NotZip)?;
    let mut entries = Vec::with_capacity(zip.len());
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut e = zip
            .by_index(i)
            .map_err(|e| BundleError::Invalid(e.to_string()))?;
        let raw = e.name().map(|n| n.into_owned()).unwrap_or_default();
        let Some(name) = e.enclosed_name() else {
            return Err(BundleError::PathEscape(raw));
        };
        if name
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(BundleError::PathEscape(raw));
        }
        if e.is_dir() {
            continue;
        }
        if e.size() > MAX_ENTRY_BYTES {
            return Err(BundleError::TooLarge(raw));
        }
        total += e.size();
        if total > MAX_BUNDLE_BYTES {
            return Err(BundleError::TooLarge("the bundle".into()));
        }
        let mut buf = Vec::new();
        // bounded: a lying size header cannot make this unbounded
        (&mut e)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| BundleError::Invalid(e.to_string()))?;
        if buf.len() as u64 > MAX_ENTRY_BYTES {
            return Err(BundleError::TooLarge(raw));
        }
        entries.push((name, buf));
    }
    let manifest = entries
        .iter()
        .find(|(n, _)| n.as_os_str() == "manifest.toml")
        .ok_or(BundleError::NoManifest)?;
    let table = std::str::from_utf8(&manifest.1)
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .ok_or_else(|| BundleError::Invalid("manifest.toml is not TOML".into()))?;
    let format = table
        .get("format")
        .and_then(toml::Value::as_integer)
        .and_then(|f| u32::try_from(f).ok())
        .ok_or_else(|| BundleError::Invalid("manifest.toml has no format".into()))?;
    if format > BUNDLE_FORMAT {
        return Err(BundleError::NewerFormat(format));
    }
    let text = |k: &str| {
        table
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    Ok(Bundle {
        manifest: Manifest {
            format,
            app_version: text("app_version"),
            created: text("created"),
        },
        entries,
    })
}

/// Where an entry goes.
enum Kind<'a> {
    House(&'a str),
    /// A stored image of the houses (1.3 underlays): `houses/assets/<id>.png`.
    Asset(&'a str),
    Theme(&'a str),
    Config,
    Hub,
    Credentials,
    Other,
}

fn kind(p: &Path) -> Kind<'_> {
    let parts: Vec<&str> = p.iter().filter_map(|c| c.to_str()).collect();
    match parts.as_slice() {
        ["houses", f] if f.ends_with(".ron") => Kind::House(f),
        ["houses", "assets", f] if f.strip_suffix(".png").is_some_and(crate::assets::valid_id) => {
            Kind::Asset(f)
        }
        ["themes", f] if f.ends_with(".toml") => Kind::Theme(f),
        ["config.toml"] => Kind::Config,
        ["hub.toml"] => Kind::Hub,
        ["credentials.toml"] => Kind::Credentials,
        _ => Kind::Other,
    }
}

impl Bundle {
    pub fn has_credentials(&self) -> bool {
        self.entries
            .iter()
            .any(|(p, _)| matches!(kind(p), Kind::Credentials))
    }
}

/// Top-level key changes between two TOML documents (`key: old → new`); tables compare
/// as a whole.
fn changes(prefix: &str, old: Option<&[u8]>, new: &[u8], out: &mut Vec<Box<str>>) {
    let parse = |b: &[u8]| {
        std::str::from_utf8(b)
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .unwrap_or_default()
    };
    let old = old.map(parse).unwrap_or_default();
    let new = parse(new);
    let show = |v: Option<&toml::Value>| match v {
        None => "–".to_owned(),
        Some(toml::Value::Table(_)) => "{…}".to_owned(),
        Some(v) => v.to_string(),
    };
    let mut keys: Vec<&String> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        if old.get(k) != new.get(k) {
            out.push(format!("{prefix}{k}: {} ➡ {}", show(old.get(k)), show(new.get(k))).into());
        }
    }
}

/// What [`apply`] would change.
pub fn diff(b: &Bundle, to: &ImportTargets<'_>) -> BundleDiff {
    let mut d = BundleDiff {
        app_version: b.manifest.app_version.as_str().into(),
        has_credentials: b.has_credentials(),
        ..BundleDiff::default()
    };
    for (p, bytes) in &b.entries {
        match kind(p) {
            Kind::House(f) => d.houses_new.push(f.into()),
            Kind::Asset(_) => {}
            Kind::Theme(f) => {
                if to.config_dir.join("themes").join(f).exists() {
                    d.themes_kept.push(f.into());
                } else {
                    d.themes_new.push(f.into());
                }
            }
            Kind::Config => {
                let old = std::fs::read(to.config_dir.join("config.toml")).ok();
                changes("", old.as_deref(), bytes, &mut d.config_changes);
            }
            Kind::Hub => {
                let old = std::fs::read(to.hub_toml).ok();
                changes("hub.", old.as_deref(), bytes, &mut d.config_changes);
            }
            Kind::Credentials | Kind::Other => {}
        }
    }
    d
}

/// Backs up `target` as `<name>.bak-<unix_s>` and writes `bytes` (0600).
fn replace_private(
    target: &Path,
    bytes: &[u8],
    unix_s: u64,
    notes: &mut Vec<Notice>,
) -> Result<(), Notice> {
    if target.exists() {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let bak = target.with_file_name(format!("{name}.bak-{unix_s}"));
        std::fs::copy(target, &bak).map_err(|e| write_failed(&bak, &e))?;
        tracing::info!(backup = %bak.display(), "bundle import: previous file kept");
        notes.push(Notice::new("bundle-note-backup").arg("file", &*name));
    }
    floorlight_hub::store::write_private(target, bytes).map_err(|e| write_failed(target, &e))
}

/// A write that failed: the path goes to the log, the user gets a generic message.
fn write_failed(path: &Path, e: &dyn std::fmt::Display) -> Notice {
    tracing::warn!(path = %path.display(), error = %e, "bundle import: write failed");
    Notice::new("bundle-error-write")
}

/// The file name of `p` (never the server's directories).
fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Writes the bundle into `to`: houses as new files, themes only if absent, both config
/// files after a backup, credentials only with `with_secrets`. Returns one note per step.
pub fn apply(
    b: &Bundle,
    with_secrets: bool,
    to: &ImportTargets<'_>,
    unix_s: u64,
) -> Result<Vec<Notice>, Notice> {
    let mut notes = Vec::new();
    // every document is checked before the first write
    for (p, bytes) in &b.entries {
        let bad = |what: &dyn std::fmt::Display| {
            tracing::warn!(file = %p.display(), error = %what, "bundle import: invalid file");
            Notice::new("bundle-error-invalid-file").arg("file", p.display())
        };
        match kind(p) {
            Kind::House(_) => {
                let text = std::str::from_utf8(bytes).map_err(|e| bad(&e))?;
                floorlight_house::model::from_ron_str(text).map_err(|e| bad(&e))?;
            }
            // a stored image must be a PNG within the asset limits
            Kind::Asset(_) => {
                let (w, h) = image::ImageReader::with_format(
                    std::io::Cursor::new(bytes),
                    image::ImageFormat::Png,
                )
                .into_dimensions()
                .map_err(|e| bad(&e))?;
                let max = floorlight_protocol::ASSET_MAX_PX;
                if w > max || h > max {
                    return Err(bad(&"asset larger than 2048 px"));
                }
            }
            // themes as strictly as the in-app import (review M6)
            Kind::Theme(_) => {
                let text = std::str::from_utf8(bytes).map_err(|e| bad(&e))?;
                crate::themes::check_theme(text).map_err(|e| bad(&format!("{e:?}")))?;
            }
            Kind::Config | Kind::Hub | Kind::Credentials => {
                std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|t| t.parse::<toml::Table>().ok())
                    .ok_or_else(|| bad(&"not valid TOML"))?;
            }
            Kind::Other => {}
        }
    }
    let mut config = None;
    for (p, bytes) in &b.entries {
        match kind(p) {
            Kind::House(f) => {
                std::fs::create_dir_all(to.houses_dir)
                    .map_err(|e| write_failed(to.houses_dir, &e))?;
                let out = crate::import::new_house_path(to.houses_dir, Path::new(f));
                std::fs::write(&out, bytes).map_err(|e| write_failed(&out, &e))?;
                tracing::info!(path = %out.display(), "bundle import: house written");
                notes.push(Notice::new("bundle-note-house").arg("file", file_name(&out)));
            }
            Kind::Asset(f) => {
                // content-addressed: a file that exists is the same picture
                let dir = to.houses_dir.join("assets");
                let out = dir.join(f);
                if !out.exists() {
                    std::fs::create_dir_all(&dir).map_err(|e| write_failed(&dir, &e))?;
                    std::fs::write(&out, bytes).map_err(|e| write_failed(&out, &e))?;
                }
            }
            Kind::Theme(f) => {
                let out = to.config_dir.join("themes").join(f);
                if out.exists() {
                    notes.push(Notice::new("bundle-note-theme-kept").arg("file", f));
                    continue;
                }
                let dir = to.config_dir.join("themes");
                std::fs::create_dir_all(&dir).map_err(|e| write_failed(&dir, &e))?;
                std::fs::write(&out, bytes).map_err(|e| write_failed(&out, &e))?;
                notes.push(Notice::new("bundle-note-theme").arg("file", f));
            }
            Kind::Config => config = Some(bytes),
            Kind::Hub => {
                replace_private(to.hub_toml, bytes, unix_s, &mut notes)?;
                notes.push(Notice::new("bundle-note-hub"));
            }
            Kind::Credentials if with_secrets => {
                replace_private(to.credentials, bytes, unix_s, &mut notes)?;
                notes.push(Notice::new("bundle-note-credentials"));
            }
            Kind::Credentials => {
                notes.push(Notice::new("bundle-note-credentials-skipped"));
            }
            Kind::Other => {
                if p.as_os_str() != "manifest.toml" {
                    notes.push(Notice::new("bundle-note-ignored").arg("file", p.display()));
                }
            }
        }
    }
    // last: an old bundle's config.toml still carries hub keys, split them off (P3.1.5)
    if let Some(bytes) = config {
        let target = to.config_dir.join("config.toml");
        replace_private(&target, bytes, unix_s, &mut notes)?;
        crate::config::split_settings(&target, to.hub_toml, unix_s)
            .map_err(|e| write_failed(to.hub_toml, &e))?;
        notes.push(Notice::new("bundle-note-settings"));
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_796_000_000), "2026-11-30T00:53:20Z");
    }
}
