//! Entity wire types: references, states, attributes and diffs.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Identifies a data source (one Home Assistant instance in V1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, Default)]
pub struct SourceId(pub u16);

/// A Home Assistant entity id such as `light.kitchen`.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct EntityId(pub Box<str>);

impl EntityId {
    pub fn new(id: &str) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An entity in a specific source.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct EntityRef {
    pub source: SourceId,
    pub id: EntityId,
}

impl EntityRef {
    pub fn new(source: SourceId, id: &str) -> Self {
        Self {
            source,
            id: EntityId::new(id),
        }
    }

    /// The part before the first `.`, e.g. `light` for `light.kitchen`.
    pub fn domain(&self) -> &str {
        let id = self.id.as_str();
        id.split_once('.').map_or(id, |(domain, _)| domain)
    }

    /// The spelling in config files: the plain id for source 0 (Home Assistant, and every
    /// file from before review M1), `<source>:<id>` for any other source. HA entity ids
    /// never contain `:`.
    pub fn to_stored(&self) -> String {
        match self.source.0 {
            0 => self.id.as_str().to_owned(),
            n => format!("{n}:{}", self.id.as_str()),
        }
    }

    /// The inverse of [`EntityRef::to_stored`]; `None` for an empty id or a bad source.
    pub fn from_stored(text: &str) -> Option<Self> {
        let text = text.trim();
        let (source, id) = match text.split_once(':') {
            Some((n, id)) => (n.trim().parse().ok()?, id.trim()),
            None => (0, text),
        };
        (!id.is_empty()).then(|| Self::new(SourceId(source), id))
    }
}

/// A JSON-like attribute value.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum AttrValue {
    Null,
    Bool(bool),
    Num(f64),
    Str(Box<str>),
    List(Vec<AttrValue>),
    /// Sorted by key.
    Map(Vec<(Box<str>, AttrValue)>),
}

/// Attributes sorted by key, looked up with binary search.
pub type Attributes = Vec<(Box<str>, AttrValue)>;

/// Looks up an attribute in a key-sorted attribute list.
pub fn attr<'a>(attrs: &'a Attributes, key: &str) -> Option<&'a AttrValue> {
    attrs
        .binary_search_by(|(k, _)| (**k).cmp(key))
        .ok()
        .map(|i| &attrs[i].1)
}

/// Looks up `key` in an [`AttrValue::Map`] (sorted by key); `None` for anything else.
pub fn attr_map<'a>(v: &'a AttrValue, key: &str) -> Option<&'a AttrValue> {
    match v {
        AttrValue::Map(m) => m
            .binary_search_by(|(k, _)| (**k).cmp(key))
            .ok()
            .map(|i| &m[i].1),
        _ => None,
    }
}

/// A Home Assistant event the core forwards (P4.3.2: `hydronode_incident`,
/// `hydronode_analysis`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HaEvent {
    pub event_type: Box<str>,
    /// `time_fired`, Unix seconds (0 if HA did not send a readable time).
    pub time_s: f64,
    /// The event's `data` object.
    pub data: AttrValue,
}

/// The state of one entity.
///
/// `state` is an `Arc<str>` (not `Box<str>`): applying a diff to a cache clones the
/// pointer instead of the string, which keeps the steady-state path allocation-free.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EntityState {
    pub state: Arc<str>,
    pub attributes: Attributes,
    /// Seconds since the Unix epoch.
    pub last_changed: f64,
    /// Seconds since the Unix epoch.
    pub last_updated: f64,
}

/// A change to the entity set, with the semantics of HA `subscribe_entities`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum EntityDiff {
    /// A full state for an entity (new, or replacing a known one).
    Add { id: EntityRef, state: EntityState },
    /// A partial update (`c` with `+` and `-`).
    Change {
        id: EntityRef,
        state: Option<Arc<str>>,
        set_attrs: Attributes,
        remove_attrs: Vec<Box<str>>,
        last_changed: Option<f64>,
        last_updated: Option<f64>,
    },
    /// The entity disappeared.
    Remove { id: EntityRef },
}

impl EntityDiff {
    pub fn id(&self) -> &EntityRef {
        match self {
            Self::Add { id, .. } | Self::Change { id, .. } | Self::Remove { id } => id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review M1: a stored entity keeps its source; a plain id (old files) is source 0.
    #[test]
    fn stored_spelling_round_trips() {
        let primary = EntityRef::new(SourceId(0), "light.a");
        let office = EntityRef::new(SourceId(1), "switch.office_fan");
        assert_eq!(primary.to_stored(), "light.a");
        assert_eq!(office.to_stored(), "1:switch.office_fan");
        for e in [&primary, &office] {
            assert_eq!(EntityRef::from_stored(&e.to_stored()).as_ref(), Some(e));
        }
        assert_eq!(EntityRef::from_stored(" light.a "), Some(primary));
        assert_eq!(EntityRef::from_stored(""), None);
        assert_eq!(EntityRef::from_stored("x:light.a"), None);
        assert_eq!(EntityRef::from_stored("1:"), None);
    }

    #[test]
    fn domain_is_prefix() {
        assert_eq!(
            EntityRef::new(SourceId(0), "light.kitchen").domain(),
            "light"
        );
        assert_eq!(EntityRef::new(SourceId(0), "nodot").domain(), "nodot");
    }

    #[test]
    fn attr_lookup_binary_search() {
        let attrs: Attributes = vec![
            ("a".into(), AttrValue::Num(1.0)),
            ("brightness".into(), AttrValue::Num(255.0)),
            ("z".into(), AttrValue::Null),
        ];
        assert_eq!(attr(&attrs, "brightness"), Some(&AttrValue::Num(255.0)));
        assert_eq!(attr(&attrs, "missing"), None);
    }
}
