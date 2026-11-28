//! Authoritative entity cache with HA `subscribe_entities` diff semantics.

use std::collections::HashMap;

use floorlight_protocol::{AttrValue, Attributes, EntityDiff, EntityRef, EntityState};

/// A dense, process-unique handle for an entity in a cache.
///
/// Keys are never reused within a process: the renderer may still hold a key after the
/// entity is removed, and a stale key must never point at a different entity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct EntityKey(pub u32);

impl EntityKey {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Entity states indexed by [`EntityKey`].
#[derive(Default, Debug)]
pub struct EntityCache {
    slots: Vec<Option<(EntityRef, EntityState)>>,
    index: HashMap<EntityRef, EntityKey>,
    /// Scratch for `replace_all`, reused between calls.
    seen: Vec<bool>,
}

impl EntityCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies one diff. Returns the key of the affected entity, or `None` when the diff
    /// was ignored (a change or removal for an entity the cache does not know).
    pub fn apply(&mut self, diff: &EntityDiff) -> Option<EntityKey> {
        match diff {
            EntityDiff::Add { id, state } => Some(self.upsert(id, state)),
            EntityDiff::Change {
                id,
                state,
                set_attrs,
                remove_attrs,
                last_changed,
                last_updated,
            } => {
                let Some(&key) = self.index.get(id) else {
                    tracing::warn!(entity = id.id.as_str(), "change for unknown entity ignored");
                    return None;
                };
                let (_, current) = self.slots[key.index()].as_mut()?;
                if let Some(state) = state
                    && *current.state != **state
                {
                    current.state = state.clone();
                }
                for (k, v) in set_attrs {
                    set_attr(&mut current.attributes, k, v);
                }
                for k in remove_attrs {
                    if let Ok(i) = current.attributes.binary_search_by(|(a, _)| a.cmp(k)) {
                        current.attributes.remove(i);
                    }
                }
                if let Some(lc) = last_changed {
                    current.last_changed = *lc;
                }
                if let Some(lu) = last_updated {
                    current.last_updated = *lu;
                }
                Some(key)
            }
            EntityDiff::Remove { id } => {
                let key = self.index.remove(id)?;
                self.slots[key.index()] = None;
                Some(key)
            }
        }
    }

    /// Replaces the whole entity set with a snapshot (a full resync).
    /// Pushes every key whose state changed, appeared or disappeared onto `changed`.
    pub fn replace_all(
        &mut self,
        snapshot: &[(EntityRef, EntityState)],
        changed: &mut Vec<EntityKey>,
    ) {
        self.seen.clear();
        self.seen.resize(self.slots.len(), false);
        for (id, state) in snapshot {
            let before = self.index.get(id).copied();
            let same = before
                .and_then(|k| self.get(k))
                .is_some_and(|old| old == state);
            let key = self.upsert(id, state);
            if key.index() >= self.seen.len() {
                self.seen.resize(key.index() + 1, false);
            }
            self.seen[key.index()] = true;
            if !same {
                changed.push(key);
            }
        }
        for i in 0..self.slots.len() {
            if !self.seen[i]
                && let Some((id, _)) = self.slots[i].take()
            {
                self.index.remove(&id);
                changed.push(EntityKey(i as u32));
            }
        }
    }

    pub fn key_of(&self, id: &EntityRef) -> Option<EntityKey> {
        self.index.get(id).copied()
    }

    pub fn get(&self, key: EntityKey) -> Option<&EntityState> {
        self.slots.get(key.index())?.as_ref().map(|(_, s)| s)
    }

    pub fn id_of(&self, key: EntityKey) -> Option<&EntityRef> {
        self.slots.get(key.index())?.as_ref().map(|(id, _)| id)
    }

    /// Number of live entities.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Upper bound (exclusive) of all keys handed out so far.
    pub fn key_capacity(&self) -> usize {
        self.slots.len()
    }

    /// Live entities in key order.
    pub fn iter(&self) -> impl Iterator<Item = (EntityKey, &EntityRef, &EntityState)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|(id, st)| (EntityKey(i as u32), id, st)))
    }

    fn upsert(&mut self, id: &EntityRef, state: &EntityState) -> EntityKey {
        if let Some(&key) = self.index.get(id) {
            if let Some((_, current)) = self.slots[key.index()].as_mut() {
                current.clone_from(state);
            }
            key
        } else {
            let key =
                EntityKey(u32::try_from(self.slots.len()).expect("more than u32::MAX entity keys"));
            self.slots.push(Some((id.clone(), state.clone())));
            self.index.insert(id.clone(), key);
            key
        }
    }
}

/// Sets `key` in a key-sorted attribute list, replacing the value in place when present.
pub(crate) fn set_attr(attrs: &mut Attributes, key: &str, value: &AttrValue) {
    match attrs.binary_search_by(|(k, _)| (**k).cmp(key)) {
        Ok(i) => {
            if attrs[i].1 != *value {
                attrs[i].1.clone_from(value);
            }
        }
        Err(i) => attrs.insert(i, (key.into(), value.clone())),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_protocol::{
        AttrValue, Attributes, EntityDiff, EntityRef, EntityState, SourceId,
    };

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, attributes: Attributes) -> EntityState {
        EntityState {
            state: state.into(),
            attributes,
            last_changed: 1.0,
            last_updated: 1.0,
        }
    }

    fn add(id: &str, state: &str, attributes: Attributes) -> EntityDiff {
        EntityDiff::Add {
            id: r(id),
            state: st(state, attributes),
        }
    }

    fn change_state(id: &str, state: &str) -> EntityDiff {
        EntityDiff::Change {
            id: r(id),
            state: Some(Arc::from(state)),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: Some(2.0),
            last_updated: Some(2.0),
        }
    }

    #[test]
    fn add_then_get() {
        let mut cache = EntityCache::new();
        let key = cache.apply(&add("light.a", "on", vec![])).unwrap();
        assert_eq!(&*cache.get(key).unwrap().state, "on");
        assert_eq!(cache.key_of(&r("light.a")), Some(key));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn add_for_known_entity_replaces_state_and_keeps_key() {
        let mut cache = EntityCache::new();
        let k1 = cache.apply(&add("light.a", "on", vec![])).unwrap();
        let k2 = cache.apply(&add("light.a", "off", vec![])).unwrap();
        assert_eq!(k1, k2);
        assert_eq!(&*cache.get(k1).unwrap().state, "off");
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn change_sets_state_and_attrs_and_removes_attrs() {
        let mut cache = EntityCache::new();
        let attrs = vec![
            ("brightness".into(), AttrValue::Num(255.0)),
            ("color_mode".into(), AttrValue::Str("hs".into())),
        ];
        let key = cache.apply(&add("light.a", "on", attrs)).unwrap();
        let diff = EntityDiff::Change {
            id: r("light.a"),
            state: Some("off".into()),
            set_attrs: vec![("brightness".into(), AttrValue::Num(0.0))],
            remove_attrs: vec!["color_mode".into()],
            last_changed: Some(5.0),
            last_updated: None,
        };
        assert_eq!(cache.apply(&diff), Some(key));
        let s = cache.get(key).unwrap();
        assert_eq!(&*s.state, "off");
        assert_eq!(
            s.attributes,
            vec![("brightness".into(), AttrValue::Num(0.0))]
        );
        assert_eq!(s.last_changed, 5.0);
        assert_eq!(s.last_updated, 1.0);
    }

    #[test]
    fn change_inserts_new_attributes_sorted() {
        let mut cache = EntityCache::new();
        let key = cache
            .apply(&add("light.a", "on", vec![("m".into(), AttrValue::Null)]))
            .unwrap();
        let diff = EntityDiff::Change {
            id: r("light.a"),
            state: None,
            set_attrs: vec![
                ("z".into(), AttrValue::Bool(true)),
                ("a".into(), AttrValue::Num(1.0)),
            ],
            remove_attrs: vec!["not_there".into()],
            last_changed: None,
            last_updated: None,
        };
        cache.apply(&diff);
        let keys: Vec<&str> = cache
            .get(key)
            .unwrap()
            .attributes
            .iter()
            .map(|(k, _)| &**k)
            .collect();
        assert_eq!(keys, ["a", "m", "z"]);
        assert_eq!(&*cache.get(key).unwrap().state, "on");
    }

    #[test]
    fn change_unknown_entity_is_ignored() {
        let mut cache = EntityCache::new();
        assert_eq!(cache.apply(&change_state("light.ghost", "on")), None);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn remove_unknown_entity_is_ignored() {
        let mut cache = EntityCache::new();
        assert_eq!(
            cache.apply(&EntityDiff::Remove {
                id: r("light.ghost")
            }),
            None
        );
    }

    #[test]
    fn remove_frees_entity_and_key_not_reused() {
        let mut cache = EntityCache::new();
        let ka = cache.apply(&add("light.a", "on", vec![])).unwrap();
        assert_eq!(
            cache.apply(&EntityDiff::Remove { id: r("light.a") }),
            Some(ka)
        );
        assert_eq!(cache.get(ka), None);
        assert_eq!(cache.key_of(&r("light.a")), None);
        assert_eq!(cache.len(), 0);
        let kb = cache.apply(&add("light.b", "on", vec![])).unwrap();
        assert_ne!(ka, kb);
        // re-adding a removed id gets a fresh key too
        let ka2 = cache.apply(&add("light.a", "on", vec![])).unwrap();
        assert_ne!(ka, ka2);
    }

    #[test]
    fn replace_all_drops_missing_entities() {
        let mut cache = EntityCache::new();
        let ka = cache.apply(&add("light.a", "on", vec![])).unwrap();
        let kb = cache.apply(&add("light.b", "on", vec![])).unwrap();
        let mut changed = Vec::new();
        cache.replace_all(
            &[
                (r("light.b"), st("off", vec![])),
                (r("light.c"), st("on", vec![])),
            ],
            &mut changed,
        );
        assert_eq!(cache.key_of(&r("light.a")), None);
        assert_eq!(cache.key_of(&r("light.b")), Some(kb));
        assert_eq!(&*cache.get(kb).unwrap().state, "off");
        let kc = cache.key_of(&r("light.c")).unwrap();
        assert_eq!(cache.len(), 2);
        changed.sort_by_key(|k| k.0);
        assert_eq!(changed, vec![ka, kb, kc]);
    }

    #[test]
    fn iter_visits_live_entities() {
        let mut cache = EntityCache::new();
        cache.apply(&add("light.a", "on", vec![]));
        cache.apply(&add("light.b", "off", vec![]));
        cache.apply(&EntityDiff::Remove { id: r("light.a") });
        let ids: Vec<&str> = cache.iter().map(|(_, id, _)| id.id.as_str()).collect();
        assert_eq!(ids, ["light.b"]);
    }
}
