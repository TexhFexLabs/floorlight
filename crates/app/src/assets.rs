//! The hub's asset store (1.3, protocol 6, ADR 0068): images that belong to a house (the
//! floor-plan underlays), kept next to the house files so web clients get them too.
//!
//! An upload (PNG or JPEG, ≤ [`ASSET_MAX_UPLOAD`]) is decoded with the artwork limits,
//! fitted into [`ASSET_MAX_PX`] (never upscaled), turned into 8-bit grey and stored as PNG
//! under `<houses>/assets/<sha256>.png`; the id is the SHA-256 of the stored bytes, so the
//! same picture stores once. Reads check the id (64 hex characters) before touching the
//! file system.

use std::path::{Path, PathBuf};

use floorlight_protocol::{ASSET_MAX_PX, ASSET_MAX_UPLOAD, Notice};

/// The asset store in `dir` (created on the first store).
pub struct AssetStore {
    dir: PathBuf,
}

/// Whether `id` is a well-formed asset id (64 lower-case hex characters).
pub fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl AssetStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    /// The directory next to the house file `house`.
    pub fn beside(house: &Path) -> Self {
        Self::new(&house.parent().unwrap_or(Path::new(".")).join("assets"))
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.png"))
    }

    /// Stores an uploaded image; answers its id and stored size, or a notice for the user.
    pub fn put(&self, bytes: &[u8]) -> Result<(Box<str>, (u32, u32)), Notice> {
        if bytes.len() > ASSET_MAX_UPLOAD {
            return Err(Notice::new("asset-too-large").arg("mib", ASSET_MAX_UPLOAD >> 20));
        }
        let img = crate::artwork::decode(bytes).map_err(|e| {
            tracing::info!(error = %e, "asset refused");
            Notice::new("asset-not-an-image")
        })?;
        let (w, h) = img.dimensions();
        let scale = (ASSET_MAX_PX as f32 / w.max(h).max(1) as f32).min(1.0);
        let (nw, nh) = (
            ((w as f32 * scale).round() as u32).clamp(1, ASSET_MAX_PX),
            ((h as f32 * scale).round() as u32).clamp(1, ASSET_MAX_PX),
        );
        let grey = image::DynamicImage::ImageRgba8(img).into_luma8();
        let grey = if (nw, nh) == (w, h) {
            grey
        } else {
            image::imageops::resize(&grey, nw, nh, image::imageops::FilterType::Triangle)
        };
        let mut png = std::io::Cursor::new(Vec::new());
        grey.write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| {
                tracing::warn!(error = %e, "asset could not be encoded");
                Notice::new("asset-store-failed")
            })?;
        let png = png.into_inner();
        let id = hex(ring::digest::digest(&ring::digest::SHA256, &png).as_ref());
        let path = self.path(&id);
        if !path.exists() {
            std::fs::create_dir_all(&self.dir)
                .and_then(|()| {
                    let tmp = self.dir.join(format!(".{id}.tmp-{}", std::process::id()));
                    std::fs::write(&tmp, &png)?;
                    std::fs::rename(&tmp, &path)
                })
                .map_err(|e| {
                    tracing::warn!(error = %e, dir = %self.dir.display(), "asset could not be written");
                    Notice::new("asset-store-failed")
                })?;
        }
        Ok((id.into(), (nw, nh)))
    }

    /// A stored asset as grey pixels, or `None` (unknown or malformed id, unreadable file).
    pub fn get(&self, id: &str) -> Option<((u32, u32), Vec<u8>)> {
        if !valid_id(id) {
            return None;
        }
        let bytes = std::fs::read(self.path(id)).ok()?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .ok()?
            .into_luma8();
        let size = img.dimensions();
        if size.0 > ASSET_MAX_PX || size.1 > ASSET_MAX_PX {
            return None;
        }
        Some((size, img.into_raw()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("floorlight-assets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_large_plan_is_fitted_into_2048_px_grey_and_stored_once() {
        let store = AssetStore::new(&tempdir("fit"));
        let (id, size) = store.put(&png(3000, 1500)).unwrap();
        assert!(valid_id(&id));
        assert_eq!(size, (2048, 1024));
        let (got, luma) = store.get(&id).unwrap();
        assert_eq!(got, size);
        assert_eq!(luma.len(), 2048 * 1024);
        // the same picture again: the same id, one file
        assert_eq!(store.put(&png(3000, 1500)).unwrap().0, id);
        assert_eq!(std::fs::read_dir(&store.dir).unwrap().count(), 1);
    }

    #[test]
    fn small_pictures_keep_their_size() {
        let store = AssetStore::new(&tempdir("small"));
        assert_eq!(store.put(&png(640, 480)).unwrap().1, (640, 480));
    }

    #[test]
    fn junk_and_bad_ids_are_refused() {
        let store = AssetStore::new(&tempdir("junk"));
        assert_eq!(
            store.put(b"not an image").unwrap_err().key.as_ref(),
            "asset-not-an-image"
        );
        assert_eq!(
            store
                .put(&vec![0; ASSET_MAX_UPLOAD + 1])
                .unwrap_err()
                .key
                .as_ref(),
            "asset-too-large"
        );
        assert!(store.get("../../etc/passwd").is_none());
        assert!(
            store.get(&"A".repeat(64)).is_none(),
            "upper case is not an id"
        );
        assert!(store.get(&"0".repeat(64)).is_none(), "unknown");
    }
}
