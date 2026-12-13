//! Floor-plan underlays on the client (1.3, ADR 0067): the upload of a picked image to the
//! hub's asset store (`ClientMsg::PutAsset`) and the textures, asked for once per asset id
//! (`ClientMsg::GetAsset`) and kept as grey egui textures.

use floorlight_house::FloorId;
use floorlight_protocol::{ASSET_MAX_UPLOAD, ClientMsg, Notice};

use crate::app::host::PickedFile;

/// An image the editor picked, on its way into the hub's asset store.
#[derive(Debug, Default)]
pub struct UnderlayUpload {
    next_req: u32,
    /// The request still unanswered and the floor the image is for.
    pending: Option<(u32, FloorId)>,
}

/// A stored upload: the floor, the asset id and the stored image's size.
pub type Stored = (FloorId, Box<str>, (u32, u32));

impl UnderlayUpload {
    /// The upload of `file` for `floor`, or the editor message key why not.
    pub fn begin(&mut self, floor: FloorId, file: &PickedFile) -> Result<ClientMsg, &'static str> {
        if file.too_large || file.bytes.len() > ASSET_MAX_UPLOAD {
            return Err("underlay-error-too-large");
        }
        if file.bytes.is_empty() {
            return Err("underlay-error-not-image");
        }
        self.next_req = self.next_req.wrapping_add(1);
        self.pending = Some((self.next_req, floor));
        Ok(ClientMsg::PutAsset {
            req: self.next_req,
            name: file.name.as_str().into(),
            bytes: file.bytes.clone(),
        })
    }

    /// Whether an upload waits for the hub.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// The hub's answer to request `req`; `None` for an answer that is not ours.
    pub fn stored(
        &mut self,
        req: u32,
        result: Result<(Box<str>, (u32, u32)), Notice>,
    ) -> Option<Result<Stored, &'static str>> {
        let (want, _) = self.pending.as_ref()?;
        if *want != req {
            return None;
        }
        let (_, floor) = self.pending.take()?;
        Some(match result {
            Ok((id, px)) => Ok((floor, id, px)),
            Err(n) => Err(match &*n.key {
                "asset-too-large" => "underlay-error-too-large",
                "asset-not-an-image" => "underlay-error-not-image",
                "asset-demo" => "underlay-error-demo",
                _ => "underlay-error-failed",
            }),
        })
    }

    /// Forgets an unanswered upload (the connection dropped).
    pub fn forget(&mut self) {
        self.pending = None;
    }
}

/// Underlay textures kept on the client (one per floor is the usual need).
pub const TEXTURES: usize = 4;

/// The textures and the requests still to send.
#[derive(Default)]
pub struct UnderlayCache {
    /// (asset id, texture); `None`: the hub has no such asset.
    textures: Vec<(Box<str>, Option<egui::TextureHandle>)>,
    requested: Vec<Box<str>>,
    wanted: Vec<Box<str>>,
}

impl UnderlayCache {
    /// The texture of asset `id`; an unknown id is asked for once.
    pub fn lookup(&mut self, id: &str) -> Option<egui::TextureId> {
        if let Some((_, t)) = self.textures.iter().find(|(k, _)| **k == *id) {
            return t.as_ref().map(egui::TextureHandle::id);
        }
        if !self.requested.iter().any(|k| **k == *id) {
            self.requested.push(id.into());
            self.wanted.push(id.into());
        }
        None
    }

    /// An answer from the hub (empty `luma`: no such asset).
    pub fn insert(&mut self, ctx: &egui::Context, id: Box<str>, px: (u32, u32), luma: &[u8]) {
        self.requested.retain(|k| *k != id);
        let (w, h) = (px.0 as usize, px.1 as usize);
        let tex = (w * h == luma.len() && !luma.is_empty()).then(|| {
            let img = egui::ColorImage::from_gray([w, h], luma);
            ctx.load_texture(format!("underlay-{id}"), img, egui::TextureOptions::LINEAR)
        });
        self.textures.retain(|(k, _)| *k != id);
        if self.textures.len() >= TEXTURES {
            self.textures.remove(0);
        }
        self.textures.push((id, tex));
    }

    /// The ids to ask the hub for since the last call.
    pub fn take_wanted(&mut self) -> Vec<Box<str>> {
        std::mem::take(&mut self.wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::host::FilePurpose;

    fn file(bytes: Vec<u8>, too_large: bool) -> PickedFile {
        PickedFile {
            purpose: FilePurpose::Underlay,
            name: "plan.png".into(),
            bytes,
            too_large,
        }
    }

    #[test]
    fn an_upload_is_matched_to_its_answer_and_floor() {
        let mut up = UnderlayUpload::default();
        let floor = FloorId("ground".into());
        let Ok(ClientMsg::PutAsset { req, name, bytes }) =
            up.begin(floor.clone(), &file(vec![1, 2], false))
        else {
            panic!("an upload")
        };
        assert_eq!((&*name, bytes.as_slice()), ("plan.png", &[1u8, 2][..]));
        assert!(up.busy());
        // someone else's answer is not ours
        assert!(up.stored(req + 1, Ok(("x".into(), (1, 1)))).is_none());
        let got = up.stored(req, Ok(("ab".into(), (300, 200)))).unwrap();
        assert_eq!(got, Ok((floor, "ab".into(), (300, 200))));
        assert!(!up.busy());
        assert!(
            up.stored(req, Ok(("ab".into(), (1, 1)))).is_none(),
            "answered once"
        );
    }

    #[test]
    fn refusals_become_editor_messages() {
        let mut up = UnderlayUpload::default();
        let f = FloorId("f".into());
        assert_eq!(
            up.begin(f.clone(), &file(Vec::new(), true)),
            Err("underlay-error-too-large")
        );
        assert_eq!(
            up.begin(f.clone(), &file(Vec::new(), false)),
            Err("underlay-error-not-image")
        );
        assert!(!up.busy());
        for (key, want) in [
            ("asset-not-an-image", "underlay-error-not-image"),
            ("asset-too-large", "underlay-error-too-large"),
            ("asset-demo", "underlay-error-demo"),
            ("asset-store-failed", "underlay-error-failed"),
        ] {
            let Ok(ClientMsg::PutAsset { req, .. }) = up.begin(f.clone(), &file(vec![1], false))
            else {
                panic!()
            };
            assert_eq!(up.stored(req, Err(Notice::new(key))), Some(Err(want)));
        }
    }

    #[test]
    fn an_asset_is_asked_for_once_and_then_served() {
        let ctx = egui::Context::default();
        let mut c = UnderlayCache::default();
        assert!(c.lookup("a").is_none());
        assert!(c.lookup("a").is_none());
        assert_eq!(c.take_wanted(), vec![Box::<str>::from("a")]);
        assert!(c.take_wanted().is_empty());
        c.insert(&ctx, "a".into(), (2, 2), &[0, 64, 128, 255]);
        assert!(c.lookup("a").is_some());
        // a missing asset is remembered, not asked for again
        c.lookup("b");
        c.take_wanted();
        c.insert(&ctx, "b".into(), (0, 0), &[]);
        assert!(c.lookup("b").is_none());
        assert!(c.take_wanted().is_empty());
    }
}
