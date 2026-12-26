//! The embedded browser client (feature `web-assets`, P3.3.3): `build.rs` turns `dist/`
//! into [`ASSETS`]. A gzip sibling is served when the browser accepts it.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// One embedded file.
pub struct Asset {
    /// Relative to the site root, without a leading `/` (`index.html`, `icons/icon-192.png`).
    pub path: &'static str,
    /// The plain bytes; empty for a large file that is embedded gzip-only (`build.rs`).
    pub raw: &'static [u8],
    pub gz: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

/// An embedded file's bytes (uncompressed); `None` for gzip-only files.
pub fn raw(path: &str) -> Option<&'static [u8]> {
    ASSETS
        .iter()
        .find(|a| a.path == path)
        .map(|a| a.raw)
        .filter(|r| !r.is_empty())
}

/// Inflates a gzip-only file for a client that refuses gzip (rare: every browser accepts
/// it). `None` when the embedded data is broken.
fn inflate(gz: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(gz)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

/// Whether this hub carries the web client.
pub fn embedded() -> bool {
    ASSETS.iter().any(|a| a.path == "index.html")
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "webmanifest" => "application/manifest+json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// Built files carry a content hash (`name-0123456789abcdef.js` or Vite's
/// `assets/name-Ab12Cd34.js`) and never change; everything else is revalidated.
fn is_hashed(path: &str) -> bool {
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    let legacy_hex = stem.rsplit_once('-').is_some_and(|(_, h)| {
        h.len() == 16
            && h.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    });
    let vite_asset = path.starts_with("assets/")
        && stem.rsplit_once('-').is_some_and(|(_, h)| {
            h.len() >= 8
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        });
    let font = path.starts_with("fonts/") && (path.ends_with(".woff2") || path.ends_with(".ttf"));
    legacy_hex || vite_asset || font
}

/// Whether `Accept-Encoding` allows gzip (and does not refuse it with `q=0`).
fn accepts_gzip(accept: Option<&str>) -> bool {
    accept.is_some_and(|v| {
        v.split(',').any(|part| {
            let mut it = part.split(';');
            let coding = it.next().unwrap_or_default().trim();
            let refused = it.any(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
                    .is_some_and(|q| q == 0.0)
            });
            (coding.eq_ignore_ascii_case("gzip") || coding == "*") && !refused
        })
    })
}

/// Serves `path` from `table`: the gzip variant when accepted, `404` when unknown.
pub fn serve_from(table: &[Asset], path: &str, accept_encoding: Option<&str>) -> Response {
    let path = path.trim_start_matches('/');
    let Some(asset) = table.iter().find(|a| a.path == path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut res = match asset.gz {
        Some(gz) if accepts_gzip(accept_encoding) => (StatusCode::OK, gz).into_response(),
        Some(gz) if asset.raw.is_empty() => match inflate(gz) {
            Some(plain) => (StatusCode::OK, plain).into_response(),
            None => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        _ => (StatusCode::OK, asset.raw).into_response(),
    };
    let gz = asset.gz.is_some() && accepts_gzip(accept_encoding);
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(path)),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if is_hashed(path) {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if gz {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    res
}

/// Serves an embedded file.
pub fn serve(path: &str, accept_encoding: Option<&str>) -> Response {
    serve_from(ASSETS, path, accept_encoding)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &[Asset] = &[
        Asset {
            path: "index.html",
            raw: b"<html>",
            gz: Some(b"GZ-HTML"),
        },
        Asset {
            path: "floorlight_web-0123456789abcdef.wasm",
            raw: b"\0asm",
            gz: None,
        },
    ];

    fn header(r: &Response, name: header::HeaderName) -> Option<&str> {
        r.headers().get(name).and_then(|v| v.to_str().ok())
    }

    #[test]
    fn gzip_is_served_when_accepted() {
        let r = serve_from(TABLE, "/index.html", Some("gzip, br"));
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(header(&r, header::CONTENT_ENCODING), Some("gzip"));
        assert_eq!(header(&r, header::CACHE_CONTROL), Some("no-cache"));
        assert!(
            header(&r, header::CONTENT_TYPE)
                .unwrap()
                .starts_with("text/html")
        );
        let r = serve_from(TABLE, "index.html", None);
        assert_eq!(header(&r, header::CONTENT_ENCODING), None, "the raw body");
        let r = serve_from(TABLE, "index.html", Some("gzip;q=0, br"));
        assert_eq!(header(&r, header::CONTENT_ENCODING), None, "gzip refused");
    }

    #[test]
    fn hashed_assets_are_immutable() {
        let r = serve_from(TABLE, "floorlight_web-0123456789abcdef.wasm", Some("gzip"));
        assert_eq!(header(&r, header::CONTENT_TYPE), Some("application/wasm"));
        assert_eq!(header(&r, header::CONTENT_ENCODING), None, "no gz sibling");
        assert!(
            header(&r, header::CACHE_CONTROL)
                .unwrap()
                .contains("immutable")
        );
    }

    #[test]
    fn unknown_asset_is_404() {
        assert_eq!(
            serve_from(TABLE, "/secret.toml", Some("gzip")).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            serve_from(TABLE, "/../index.html", None).status(),
            StatusCode::NOT_FOUND
        );
    }

    /// 1.3 binary budget: a large file is embedded gzip-only; a client without gzip gets
    /// it inflated, a browser gets the gzip as before.
    #[test]
    fn gzip_only_files_inflate_for_clients_without_gzip() {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(b"plain wasm bytes").unwrap();
        let gz: &'static [u8] = Box::leak(enc.finish().unwrap().into_boxed_slice());
        let table: &'static [Asset] = Box::leak(Box::new([Asset {
            path: "big.wasm",
            raw: &[],
            gz: Some(gz),
        }]));
        let r = serve_from(table, "/big.wasm", Some("gzip"));
        assert_eq!(header(&r, header::CONTENT_ENCODING), Some("gzip"));
        let r = serve_from(table, "/big.wasm", None);
        assert_eq!(header(&r, header::CONTENT_ENCODING), None);
        assert_eq!(r.status(), StatusCode::OK);
    }
}
