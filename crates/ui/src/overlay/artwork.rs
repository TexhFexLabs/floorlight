//! Media artwork on the client (P4.2.1): egui textures by picture key, asked for once per
//! key from the core host (`ClientMsg::GetArtwork`).

use std::collections::VecDeque;

use floorlight_core::Replica;
use floorlight_protocol::{AttrValue, EntityRef, artwork_key, attr};

/// Textures kept on the client.
pub const CLIENT_ENTRIES: usize = 16;

/// Artwork textures and the requests still to send.
#[derive(Default)]
pub struct ArtworkCache {
    /// Most recently used last; `None`: the core host has none for this key.
    textures: VecDeque<(u64, Option<egui::TextureHandle>)>,
    /// Keys asked for and not answered yet.
    requested: Vec<u64>,
    /// Entities to ask the core host for.
    wanted: Vec<EntityRef>,
}

/// The key of `entity`'s current picture, if it has one.
pub fn picture_key(replica: &Replica, entity: &EntityRef) -> Option<u64> {
    match attr(&replica.view(entity)?.attributes, "entity_picture") {
        Some(AttrValue::Str(p)) if !p.is_empty() => Some(artwork_key(p)),
        _ => None,
    }
}

impl ArtworkCache {
    /// The texture for `entity`'s current picture. Unknown pictures are asked for once.
    pub fn lookup(&mut self, replica: &Replica, entity: &EntityRef) -> Option<egui::TextureId> {
        let key = picture_key(replica, entity)?;
        if let Some(i) = self.textures.iter().position(|(k, _)| *k == key) {
            let hit = self.textures.remove(i)?;
            let id = hit.1.as_ref().map(egui::TextureHandle::id);
            self.textures.push_back(hit);
            return id;
        }
        if !self.requested.contains(&key) {
            self.requested.push(key);
            self.wanted.push(entity.clone());
        }
        None
    }

    /// An answer from the core host (empty `rgba`: none available).
    pub fn insert(&mut self, ctx: &egui::Context, key: u64, size: (u16, u16), rgba: &[u8]) {
        self.requested.retain(|k| *k != key);
        let (w, h) = (usize::from(size.0), usize::from(size.1));
        let tex = (w * h * 4 == rgba.len() && !rgba.is_empty()).then(|| {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], rgba);
            ctx.load_texture(
                format!("artwork-{key:x}"),
                img,
                egui::TextureOptions::LINEAR,
            )
        });
        self.textures.retain(|(k, _)| *k != key);
        if self.textures.len() >= CLIENT_ENTRIES {
            self.textures.pop_front();
        }
        self.textures.push_back((key, tex));
    }

    /// The entities to ask the core host for since the last call.
    pub fn take_wanted(&mut self) -> Vec<EntityRef> {
        std::mem::take(&mut self.wanted)
    }

    /// Forgets the open requests (the connection dropped: they are asked for again).
    pub fn forget_requests(&mut self) {
        self.requested.clear();
        self.wanted.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::{EntityState, ServerMsg, SourceId};

    fn replica(picture: &str) -> (Replica, EntityRef) {
        let id = EntityRef::new(SourceId(0), "media_player.tv");
        let mut r = Replica::new();
        r.apply(
            &ServerMsg::Snapshot {
                entities: vec![(
                    id.clone(),
                    EntityState {
                        state: "playing".into(),
                        attributes: vec![("entity_picture".into(), AttrValue::Str(picture.into()))],
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                )],
            },
            0,
        );
        (r, id)
    }

    #[test]
    fn asks_once_per_picture_and_uses_the_answer() {
        let (r, id) = replica("/api/p?x=1");
        let mut c = ArtworkCache::default();
        assert_eq!(c.lookup(&r, &id), None);
        assert_eq!(c.lookup(&r, &id), None);
        assert_eq!(c.take_wanted(), vec![id.clone()], "asked once");
        let ctx = egui::Context::default();
        let key = artwork_key("/api/p?x=1");
        c.insert(&ctx, key, (2, 2), &[255; 16]);
        assert!(c.lookup(&r, &id).is_some());
        // a new track: a new picture, asked for again
        let (r2, _) = replica("/api/p?x=2");
        assert_eq!(c.lookup(&r2, &id), None);
        assert_eq!(c.take_wanted().len(), 1);
        // an empty answer is remembered as "none"
        c.insert(&ctx, artwork_key("/api/p?x=2"), (0, 0), &[]);
        assert_eq!(c.lookup(&r2, &id), None);
        assert!(c.take_wanted().is_empty());
    }
}
