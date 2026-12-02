//! The embedded browser client (feature `web-assets`, P3.3.3): `build.rs` turns `dist/`
//! into [`ASSETS`]. A gzip sibling is served when the browser accepts it.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// One embedded file.
pub struct Asset {
    /// Relative to the site root, without a leading `/` (`index.html`, `icons/icon-192.png`).
    pub path: &'static str,
    pub raw: &'static [u8],
    pub gz: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

/// An embedded file's bytes (uncompressed).
pub fn raw(path: &str) -> Option<&'static [u8]> {
    ASSETS.iter().find(|a| a.path == path).map(|a| a.raw)
}

/// Whether this hub carries the web client.
pub fn embedded() -> bool {
    ASSETS.iter().any(|a| a.path == "index.html")
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "webmanifest" => "application/manifest+json",
        "png" => "image/png",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// Built files carry a 16-digit content hash (`name-0123456789abcdef.js`) and never
/// change; everything else is revalidated.
fn is_hashed(path: &str) -> bool {
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    stem.rsplit_once('-').is_some_and(|(_, h)| {
        h.len() == 16
            && h.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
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
    let (body, gz) = match asset.gz {
        Some(gz) if accepts_gzip(accept_encoding) => (gz, true),
        _ => (asset.raw, false),
    };
    let mut res = (StatusCode::OK, body).into_response();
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
}
