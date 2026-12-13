//! Camera snapshots on the core host (1.3, protocol 6, ADR 0068).
//!
//! A client names a `camera.*` entity; the core host fetches
//! `/api/camera_proxy/<entity>` from the HA origin with the bearer token, fits the picture
//! into [`CAMERA_MAX_PX`] and answers with RGB8. Clients never see the HA URL or the
//! token. No live stream: the client asks again every 10 s while the panel is open.
//!
//! One fetch per camera serves every session that asks within [`FRESH_MS`] (several
//! phones looking at the same door make one HA call), at most [`MAX_FETCHES`] run at once,
//! an LRU keeps [`CACHE_ENTRIES`] pictures, and a failure is remembered for
//! [`NEGATIVE_TTL_MS`].

use std::collections::VecDeque;
use std::sync::Arc;

use floorlight_core::Core;
use floorlight_ha::Token;
use floorlight_hub::fanout::SessionId;
use floorlight_protocol::{CAMERA_MAX_PX, EntityRef, ServerMsg};

/// Pictures kept on the core host.
pub const CACHE_ENTRIES: usize = 8;
/// A picture younger than this is served from the cache.
pub const FRESH_MS: u64 = 10_000;
/// A failed camera is not fetched again for this long.
pub const NEGATIVE_TTL_MS: u64 = 10_000;
/// Fetches running at once.
pub const MAX_FETCHES: usize = 2;
/// Larger bodies are refused.
pub const MAX_BODY: u64 = 8 << 20;

/// A fitted picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub size: (u16, u16),
    pub rgb: Vec<u8>,
    /// Unix ms of the fetch.
    pub taken_ms: u64,
}

/// One fetch to run off the I/O loop.
#[derive(Clone)]
pub struct CameraJob {
    pub entity: EntityRef,
    url: String,
    bearer: String,
    agent: ureq::Agent,
}

struct Waiting {
    entity: EntityRef,
    sessions: Vec<SessionId>,
    job: Option<CameraJob>,
}

/// The camera service of the core host.
pub struct Cameras {
    ha_base: Option<String>,
    token: Token,
    agent: ureq::Agent,
    /// (entity, monotonic ms of the fetch, picture); most recently used last.
    cache: VecDeque<(EntityRef, u64, Arc<Snapshot>)>,
    failed: Vec<(EntityRef, u64)>,
    waiting: Vec<Waiting>,
    running: usize,
}

/// The empty answer: no picture of `entity` (unknown, failed, or not for this session).
pub fn unavailable(entity: EntityRef) -> ServerMsg {
    ServerMsg::CameraSnapshot {
        entity,
        size: (0, 0),
        rgb: Vec::new(),
        taken_ms: 0,
    }
}

fn reply(entity: &EntityRef, snap: Option<&Snapshot>) -> ServerMsg {
    match snap {
        Some(s) => ServerMsg::CameraSnapshot {
            entity: entity.clone(),
            size: s.size,
            rgb: s.rgb.clone(),
            taken_ms: s.taken_ms,
        },
        None => unavailable(entity.clone()),
    }
}

impl Cameras {
    /// `ha_ws_url` is the HA WebSocket URL (empty: no HA, every request fails);
    /// `ha_ca_pem` the custom CA HA uses, if any.
    pub fn new(ha_ws_url: &str, token: Token, ha_ca_pem: Option<&[u8]>) -> Self {
        Self {
            ha_base: crate::artwork::http_base(ha_ws_url),
            token,
            agent: crate::artwork::http_agent(ha_ca_pem, true),
            cache: VecDeque::with_capacity(CACHE_ENTRIES),
            failed: Vec::new(),
            waiting: Vec::new(),
            running: 0,
        }
    }

    /// A session asks for `entity`'s picture. A fresh cached one or a known failure is
    /// answered at once; otherwise a fetch is queued ([`Cameras::take_jobs`]) and the
    /// answer comes from [`Cameras::on_fetched`].
    pub fn request(
        &mut self,
        session: SessionId,
        entity: &EntityRef,
        core: &Core,
        now_ms: u64,
    ) -> Option<ServerMsg> {
        // only cameras the core knows: never a free URL through the token
        if entity.domain() != "camera" || core.entity(entity).is_none() {
            return Some(reply(entity, None));
        }
        if let Some(i) = self
            .cache
            .iter()
            .position(|(e, at, _)| e == entity && now_ms.saturating_sub(*at) < FRESH_MS)
        {
            let hit = self.cache.remove(i)?;
            let msg = reply(entity, Some(&hit.2));
            self.cache.push_back(hit);
            return Some(msg);
        }
        self.failed.retain(|(_, until)| *until > now_ms);
        if self.failed.iter().any(|(e, _)| e == entity) {
            return Some(reply(entity, None));
        }
        if let Some(w) = self.waiting.iter_mut().find(|w| w.entity == *entity) {
            if !w.sessions.contains(&session) {
                w.sessions.push(session);
            }
            return None;
        }
        let Some(base) = &self.ha_base else {
            return Some(reply(entity, None));
        };
        self.waiting.push(Waiting {
            entity: entity.clone(),
            sessions: vec![session],
            job: Some(CameraJob {
                entity: entity.clone(),
                url: format!("{base}/api/camera_proxy/{}", entity.id.as_str()),
                bearer: format!("Bearer {}", self.token.expose()),
                agent: self.agent.clone(),
            }),
        });
        None
    }

    /// The fetches to start now (at most [`MAX_FETCHES`] running).
    pub fn take_jobs(&mut self) -> Vec<CameraJob> {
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

    /// A fetch finished: the answers for every session that asked.
    pub fn on_fetched(
        &mut self,
        entity: &EntityRef,
        result: Result<Snapshot, String>,
        now_ms: u64,
    ) -> Vec<(SessionId, ServerMsg)> {
        self.running = self.running.saturating_sub(1);
        let Some(i) = self.waiting.iter().position(|w| w.entity == *entity) else {
            return Vec::new();
        };
        let w = self.waiting.swap_remove(i);
        let snap = match result {
            Ok(s) => {
                let s = Arc::new(s);
                self.cache.retain(|(e, ..)| e != entity);
                if self.cache.len() >= CACHE_ENTRIES {
                    self.cache.pop_front();
                }
                self.cache.push_back((entity.clone(), now_ms, s.clone()));
                Some(s)
            }
            Err(e) => {
                tracing::info!(entity = %entity.id.as_str(), error = %e, "camera snapshot not available");
                self.failed.push((entity.clone(), now_ms + NEGATIVE_TTL_MS));
                None
            }
        };
        let msg = reply(entity, snap.as_deref());
        w.sessions.into_iter().map(|s| (s, msg.clone())).collect()
    }
}

/// Runs one fetch (blocking; call it in `spawn_blocking`). `unix_ms` stamps the picture.
pub fn fetch(job: &CameraJob, unix_ms: u64) -> Result<Snapshot, String> {
    let mut resp = job
        .agent
        .get(&job.url)
        .header("Authorization", &job.bearer)
        .call()
        .map_err(|e| e.to_string())?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let img = crate::artwork::decode(&body)?;
    Ok(fit(&img, unix_ms))
}

/// Scales `img` down so its longest side is at most [`CAMERA_MAX_PX`] (never up) and
/// drops the alpha channel.
pub fn fit(img: &image::RgbaImage, unix_ms: u64) -> Snapshot {
    let (w, h) = img.dimensions();
    let max = u32::from(CAMERA_MAX_PX);
    let scale = (max as f32 / w.max(h).max(1) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).clamp(1, max);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, max);
    let scaled = if (nw, nh) == (w, h) {
        img.clone()
    } else {
        image::imageops::resize(img, nw, nh, image::imageops::FilterType::Triangle)
    };
    let rgb: Vec<u8> = scaled
        .pixels()
        .flat_map(|p| [p.0[0], p.0[1], p.0[2]])
        .collect();
    Snapshot {
        size: (nw as u16, nh as u16),
        rgb,
        taken_ms: unix_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_the_aspect_and_never_upscales() {
        let big = image::RgbaImage::new(1920, 1080);
        let s = fit(&big, 7);
        assert_eq!(s.size, (1024, 576));
        assert_eq!(s.rgb.len(), 1024 * 576 * 3);
        assert_eq!(s.taken_ms, 7);
        let small = image::RgbaImage::new(640, 480);
        assert_eq!(fit(&small, 0).size, (640, 480));
        let tall = image::RgbaImage::new(1000, 3000);
        assert_eq!(fit(&tall, 0).size, (341, 1024));
    }
}
