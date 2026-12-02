//! Media artwork on the core host (P4.2.1, ADR 0031 addenda 13 and 14).
//!
//! A client names a media player; the core host reads its `entity_picture`, fetches the
//! image, fits it into 256 × 256 and answers with RGBA8. Clients never see the HA URL or
//! the token.
//!
//! URL rule (plan review focus 3): a relative picture (`/api/…`) is fetched from the HA
//! origin **with** `Authorization: Bearer`; an absolute `https://` URL **without**
//! credentials; anything else (plain `http://` elsewhere, `file:`, `javascript:`,
//! protocol-relative `//host`) is refused without a request.
//!
//! The fetch itself is blocking (`ureq`) and runs in `spawn_blocking`; results come back
//! through a channel into the I/O loop. At most [`MAX_FETCHES`] run at once, requests for
//! the same picture share one fetch, an LRU keeps [`CACHE_ENTRIES`] images and failures are
//! remembered for [`NEGATIVE_TTL_MS`].

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use floorlight_core::Core;
use floorlight_ha::Token;
use floorlight_hub::fanout::SessionId;
use floorlight_protocol::{AttrValue, EntityRef, ServerMsg, artwork_key, attr};

/// Artwork is fitted into a square of this many pixels.
pub const ARTWORK_PX: u32 = 256;
/// Images kept on the core host.
pub const CACHE_ENTRIES: usize = 16;
/// A whole fetch (connect, headers, body) must finish within this time.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Larger bodies are refused.
pub const MAX_BODY: u64 = 4 << 20;
/// A failed picture is not fetched again for this long.
pub const NEGATIVE_TTL_MS: u64 = 60_000;
/// Fetches running at once.
pub const MAX_FETCHES: usize = 2;

/// Extra trust for the two kinds of requests (PEM certificate files).
#[derive(Clone, Debug, Default)]
pub struct ArtworkTrust {
    /// Requests to the HA origin: the custom CA file, if HA uses one; otherwise the
    /// platform verifier.
    pub ha_ca_pem: Option<Vec<u8>>,
    /// Absolute URLs: the platform verifier unless set (tests).
    pub absolute_ca_pem: Option<Vec<u8>>,
}

/// A fitted image: always [`ARTWORK_PX`]², RGBA8, transparent letterbox.
pub type Rgba256 = Vec<u8>;

/// One fetch to run off the I/O loop.
#[derive(Clone)]
pub struct FetchJob {
    pub key: u64,
    url: String,
    bearer: Option<String>,
    agent: ureq::Agent,
}

struct Waiting {
    key: u64,
    entity: EntityRef,
    sessions: Vec<SessionId>,
    job: Option<FetchJob>,
}

/// The artwork service of the core host.
pub struct Artwork {
    ha_base: Option<String>,
    token: Token,
    ha_agent: ureq::Agent,
    abs_agent: ureq::Agent,
    /// Most recently used last.
    cache: VecDeque<(u64, Arc<Rgba256>)>,
    failed: Vec<(u64, u64)>,
    waiting: Vec<Waiting>,
    running: usize,
}

/// The HTTP base of an HA WebSocket URL: `ws` → `http`, `wss` → `https`, and the path
/// up to `/api/websocket` (or `/websocket`, the Supervisor's `/core` proxy in the add-on,
/// P8.G.1) kept, so `/api/…` paths can be appended.
pub fn http_base(ws_url: &str) -> Option<String> {
    let (scheme, rest) = ws_url.split_once("://")?;
    let scheme = match scheme {
        "ws" => "http",
        "wss" => "https",
        _ => return None,
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty() {
        return None;
    }
    let path = path.trim_end_matches('/');
    let prefix = path
        .strip_suffix("api/websocket")
        .or_else(|| path.strip_suffix("websocket"))
        .unwrap_or(path)
        .trim_end_matches('/');
    Some(if prefix.is_empty() {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}/{prefix}")
    })
}

fn agent(ca_pem: Option<&[u8]>) -> ureq::Agent {
    http_agent(ca_pem, true)
}

/// A rustls agent for HA's origin: platform roots or `ca_pem`, never a redirect.
/// `status_as_error: false` hands 4xx answers to the caller (the login flow, P6.2.1).
pub(crate) fn http_agent(ca_pem: Option<&[u8]>, status_as_error: bool) -> ureq::Agent {
    use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};
    let roots = match ca_pem {
        Some(pem) => {
            let certs: Vec<Certificate<'static>> = ureq::tls::parse_pem(pem)
                .filter_map(|i| match i {
                    Ok(ureq::tls::PemItem::Certificate(c)) => Some(c),
                    _ => None,
                })
                .collect();
            RootCerts::new_with_certs(&certs)
        }
        None => RootCerts::PlatformVerifier,
    };
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(roots)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(FETCH_TIMEOUT))
        .http_status_as_error(status_as_error)
        // a redirect could leave the HA origin with the token: never follow one
        .max_redirects(0)
        .build()
        .new_agent()
}

impl Artwork {
    /// `ha_ws_url` is the HA WebSocket URL (empty: no HA, only absolute pictures work).
    pub fn new(ha_ws_url: &str, token: Token, trust: ArtworkTrust) -> Self {
        Self {
            ha_base: http_base(ha_ws_url),
            token,
            ha_agent: agent(trust.ha_ca_pem.as_deref()),
            abs_agent: agent(trust.absolute_ca_pem.as_deref()),
            cache: VecDeque::with_capacity(CACHE_ENTRIES),
            failed: Vec::new(),
            waiting: Vec::new(),
            running: 0,
        }
    }

    fn reply(entity: &EntityRef, key: u64, image: Option<&Rgba256>) -> ServerMsg {
        match image {
            Some(rgba) => ServerMsg::Artwork {
                entity: entity.clone(),
                key,
                size: (ARTWORK_PX as u16, ARTWORK_PX as u16),
                rgba: rgba.clone(),
            },
            None => ServerMsg::Artwork {
                entity: entity.clone(),
                key,
                size: (0, 0),
                rgba: Vec::new(),
            },
        }
    }

    /// The job for `picture`, or `None` when the URL rule refuses it.
    fn job(&self, key: u64, picture: &str) -> Option<FetchJob> {
        if picture.starts_with('/') && !picture.starts_with("//") {
            let base = self.ha_base.as_ref()?;
            return Some(FetchJob {
                key,
                url: format!("{base}{picture}"),
                bearer: Some(format!("Bearer {}", self.token.expose())),
                agent: self.ha_agent.clone(),
            });
        }
        if picture.starts_with("https://") {
            return Some(FetchJob {
                key,
                url: picture.to_owned(),
                bearer: None,
                agent: self.abs_agent.clone(),
            });
        }
        None
    }

    /// A session asks for `entity`'s artwork. A cached image or a known failure is
    /// answered at once; otherwise a fetch is queued ([`Artwork::take_jobs`]) and the reply
    /// comes from [`Artwork::on_fetched`].
    pub fn request(
        &mut self,
        session: SessionId,
        entity: &EntityRef,
        core: &Core,
        now_ms: u64,
    ) -> Option<ServerMsg> {
        // only media players have artwork: a camera or person picture never leaves the
        // core host through this path, whatever the asking role (review I4)
        if entity.domain() != "media_player" {
            return Some(Self::reply(entity, artwork_key(""), None));
        }
        let picture = core
            .entity(entity)
            .and_then(|s| match attr(&s.attributes, "entity_picture") {
                Some(AttrValue::Str(p)) => Some(p.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        let key = artwork_key(&picture);
        if let Some(i) = self.cache.iter().position(|(k, _)| *k == key) {
            let hit = self.cache.remove(i).expect("index from position");
            let reply = Self::reply(entity, key, Some(&hit.1));
            self.cache.push_back(hit);
            return Some(reply);
        }
        self.failed.retain(|(_, until)| *until > now_ms);
        if self.failed.iter().any(|(k, _)| *k == key) {
            return Some(Self::reply(entity, key, None));
        }
        if let Some(w) = self.waiting.iter_mut().find(|w| w.key == key) {
            if !w.sessions.contains(&session) {
                w.sessions.push(session);
            }
            return None;
        }
        let Some(job) = self.job(key, &picture) else {
            if !picture.is_empty() {
                tracing::info!(entity = %entity.id.as_str(), "artwork URL refused");
            }
            self.failed.push((key, now_ms + NEGATIVE_TTL_MS));
            return Some(Self::reply(entity, key, None));
        };
        self.waiting.push(Waiting {
            key,
            entity: entity.clone(),
            sessions: vec![session],
            job: Some(job),
        });
        None
    }

    /// The queued fetches that may start now (at most [`MAX_FETCHES`] running).
    pub fn take_jobs(&mut self) -> Vec<FetchJob> {
        let mut out = Vec::new();
        for w in &mut self.waiting {
            if self.running >= MAX_FETCHES {
                break;
            }
            if let Some(job) = w.job.take() {
                self.running += 1;
                out.push(job);
            }
        }
        out
    }

    /// A fetch finished. Returns the replies for every session that waited for it.
    pub fn on_fetched(
        &mut self,
        key: u64,
        result: Result<Rgba256, String>,
        now_ms: u64,
    ) -> Vec<(SessionId, ServerMsg)> {
        self.running = self.running.saturating_sub(1);
        let Some(i) = self.waiting.iter().position(|w| w.key == key) else {
            return Vec::new();
        };
        let w = self.waiting.swap_remove(i);
        let image = match result {
            Ok(rgba) => {
                let rgba = Arc::new(rgba);
                if self.cache.len() >= CACHE_ENTRIES {
                    self.cache.pop_front();
                }
                self.cache.push_back((key, rgba.clone()));
                Some(rgba)
            }
            Err(e) => {
                tracing::info!(entity = %w.entity.id.as_str(), error = %e, "artwork not available");
                self.failed.push((key, now_ms + NEGATIVE_TTL_MS));
                None
            }
        };
        let msg = Self::reply(&w.entity, key, image.as_deref());
        w.sessions.into_iter().map(|s| (s, msg.clone())).collect()
    }
}

/// Runs one fetch (blocking): GET, body ≤ [`MAX_BODY`], PNG or JPEG decode, fit.
pub fn fetch(job: &FetchJob) -> Result<Rgba256, String> {
    let mut req = job.agent.get(&job.url);
    if let Some(b) = &job.bearer {
        req = req.header("Authorization", b);
    }
    let mut resp = req.call().map_err(|e| e.to_string())?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok(fit(&decode(&body)?))
}

/// The widest and tallest image [`decode`] accepts.
pub const MAX_DECODE_PX: u32 = 4096;
/// The decoder's allocation limit (one 4096² RGBA8 image).
pub const MAX_DECODE_ALLOC: u64 = 64 << 20;

/// PNG or JPEG → RGBA8. The dimensions are read from the header and checked before any
/// pixel is decoded, and the decoder runs with an allocation limit, so a small body that
/// declares a huge image cannot exhaust memory (review I1).
pub fn decode(body: &[u8]) -> Result<image::RgbaImage, String> {
    let format = image::guess_format(body).map_err(|e| e.to_string())?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Err(format!("unsupported image format {format:?}"));
    }
    let reader = || image::ImageReader::with_format(std::io::Cursor::new(body), format);
    // the header only: no pixel buffer yet
    let (w, h) = reader().into_dimensions().map_err(|e| e.to_string())?;
    if w > MAX_DECODE_PX || h > MAX_DECODE_PX {
        return Err(format!("image too large: {w} × {h}"));
    }
    let mut r = reader();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_PX);
    limits.max_image_height = Some(MAX_DECODE_PX);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    r.limits(limits);
    let img = r.decode().map_err(|e| e.to_string())?;
    // RGBA input needs no copy; others are converted once (≤ 64 MiB)
    Ok(match img {
        image::DynamicImage::ImageRgba8(i) => i,
        other => other.to_rgba8(),
    })
}

/// Scales `img` into [`ARTWORK_PX`]² keeping its aspect, centred on transparency.
pub fn fit(img: &image::RgbaImage) -> Rgba256 {
    let (w, h) = img.dimensions();
    let scale = ARTWORK_PX as f32 / w.max(h).max(1) as f32;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, ARTWORK_PX);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, ARTWORK_PX);
    let scaled = image::imageops::resize(img, nw, nh, image::imageops::FilterType::Triangle);
    let mut out = image::RgbaImage::new(ARTWORK_PX, ARTWORK_PX);
    image::imageops::overlay(
        &mut out,
        &scaled,
        i64::from((ARTWORK_PX - nw) / 2),
        i64::from((ARTWORK_PX - nh) / 2),
    );
    out.into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_base_of_ws_urls() {
        assert_eq!(
            http_base("ws://ha.local:8123/api/websocket").as_deref(),
            Some("http://ha.local:8123")
        );
        assert_eq!(
            http_base("wss://x.ui.nabu.casa/api/websocket").as_deref(),
            Some("https://x.ui.nabu.casa")
        );
        assert_eq!(http_base(""), None);
        assert_eq!(http_base("http://x/api"), None);
        // P8.G.1: the add-on reaches HA through the Supervisor's `/core` proxy; the
        // picture path must go there too, not to the Supervisor's own API (HTTP 403)
        assert_eq!(
            http_base("ws://supervisor/core/websocket").as_deref(),
            Some("http://supervisor/core")
        );
        // a reverse proxy under a path keeps it
        assert_eq!(
            http_base("wss://home.example/ha/api/websocket").as_deref(),
            Some("https://home.example/ha")
        );
    }
}
