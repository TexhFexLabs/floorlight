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

/// How deep [`AttrValue`]s may nest: a top-level value has depth 0, the items of a
/// list or map one more than the container. Decoding rejects anything deeper, so a
/// crafted frame cannot overflow the stack (quality Q-HUB-2).
pub const ATTR_MAX_DEPTH: usize = 32;

/// A JSON-like attribute value.
///
/// `Deserialize` is written by hand (in `attr_de`) to enforce [`ATTR_MAX_DEPTH`];
/// the wire format is the one `#[derive(Deserialize)]` would read.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub enum AttrValue {
    Null,
    Bool(bool),
    Num(f64),
    Str(Box<str>),
    List(Vec<AttrValue>),
    /// Sorted by key.
    Map(Vec<(Box<str>, AttrValue)>),
}

mod attr_de {
    //! A depth-limited `Deserialize` for [`AttrValue`], format-compatible with the
    //! derived one (externally tagged enum; a map is a sequence of key/value tuples).

    use std::fmt;

    use serde::de::{
        self, DeserializeSeed, Deserializer, EnumAccess, Error as _, SeqAccess, VariantAccess,
        Visitor,
    };

    use super::{ATTR_MAX_DEPTH, AttrValue};

    const VARIANTS: &[&str] = &["Null", "Bool", "Num", "Str", "List", "Map"];
    /// Upper bound for a size hint taken from the wire, so a forged length cannot
    /// reserve a huge buffer up front.
    const MAX_PREALLOC: usize = 1024;

    impl<'de> de::Deserialize<'de> for AttrValue {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Value { depth: 0 }.deserialize(deserializer)
        }
    }

    /// One value at `depth`.
    #[derive(Clone, Copy)]
    struct Value {
        depth: usize,
    }

    impl<'de> DeserializeSeed<'de> for Value {
        type Value = AttrValue;

        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<AttrValue, D::Error> {
            if self.depth > ATTR_MAX_DEPTH {
                return Err(D::Error::custom(format_args!(
                    "attribute value nested deeper than {ATTR_MAX_DEPTH}"
                )));
            }
            d.deserialize_enum("AttrValue", VARIANTS, self)
        }
    }

    impl<'de> Visitor<'de> for Value {
        type Value = AttrValue;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an attribute value")
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<AttrValue, A::Error> {
            let (variant, access) = data.variant::<Variant>()?;
            let inner = Self {
                depth: self.depth + 1,
            };
            Ok(match variant {
                Variant::Null => {
                    access.unit_variant()?;
                    AttrValue::Null
                }
                Variant::Bool => AttrValue::Bool(access.newtype_variant()?),
                Variant::Num => AttrValue::Num(access.newtype_variant()?),
                Variant::Str => AttrValue::Str(access.newtype_variant()?),
                Variant::List => AttrValue::List(access.newtype_variant_seed(List(inner))?),
                Variant::Map => AttrValue::Map(access.newtype_variant_seed(Map(inner))?),
            })
        }
    }

    enum Variant {
        Null,
        Bool,
        Num,
        Str,
        List,
        Map,
    }

    impl Variant {
        fn from_index(i: u64) -> Option<Self> {
            Some(match i {
                0 => Self::Null,
                1 => Self::Bool,
                2 => Self::Num,
                3 => Self::Str,
                4 => Self::List,
                5 => Self::Map,
                _ => return None,
            })
        }

        fn from_name(name: &str) -> Option<Self> {
            VARIANTS
                .iter()
                .position(|v| *v == name)
                .and_then(|i| Self::from_index(i as u64))
        }
    }

    impl<'de> de::Deserialize<'de> for Variant {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            d.deserialize_identifier(VariantVisitor)
        }
    }

    struct VariantVisitor;

    impl Visitor<'_> for VariantVisitor {
        type Value = Variant;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an attribute value variant")
        }

        fn visit_u64<E: de::Error>(self, i: u64) -> Result<Variant, E> {
            Variant::from_index(i).ok_or_else(|| {
                E::invalid_value(de::Unexpected::Unsigned(i), &"a variant index 0 <= i < 6")
            })
        }

        fn visit_str<E: de::Error>(self, name: &str) -> Result<Variant, E> {
            Variant::from_name(name).ok_or_else(|| E::unknown_variant(name, VARIANTS))
        }

        fn visit_bytes<E: de::Error>(self, name: &[u8]) -> Result<Variant, E> {
            let name = std::str::from_utf8(name)
                .map_err(|_| E::invalid_value(de::Unexpected::Bytes(name), &self))?;
            self.visit_str(name)
        }
    }

    /// The items of a list, each at the seed's depth.
    struct List(Value);

    impl<'de> DeserializeSeed<'de> for List {
        type Value = Vec<AttrValue>;

        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_seq(self)
        }
    }

    impl<'de> Visitor<'de> for List {
        type Value = Vec<AttrValue>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a list of attribute values")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX_PREALLOC));
            while let Some(item) = seq.next_element_seed(self.0)? {
                out.push(item);
            }
            Ok(out)
        }
    }

    /// The `(key, value)` entries of a map, values at the seed's depth.
    struct Map(Value);

    impl<'de> DeserializeSeed<'de> for Map {
        type Value = Vec<(Box<str>, AttrValue)>;

        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_seq(self)
        }
    }

    impl<'de> Visitor<'de> for Map {
        type Value = Vec<(Box<str>, AttrValue)>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a list of attribute entries")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX_PREALLOC));
            while let Some(entry) = seq.next_element_seed(Entry(self.0))? {
                out.push(entry);
            }
            Ok(out)
        }
    }

    /// One `(key, value)` tuple.
    struct Entry(Value);

    impl<'de> DeserializeSeed<'de> for Entry {
        type Value = (Box<str>, AttrValue);

        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_tuple(2, self)
        }
    }

    impl<'de> Visitor<'de> for Entry {
        type Value = (Box<str>, AttrValue);

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a key/value pair")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let key = seq
                .next_element()?
                .ok_or_else(|| A::Error::invalid_length(0, &self))?;
            let value = seq
                .next_element_seed(self.0)?
                .ok_or_else(|| A::Error::invalid_length(1, &self))?;
            Ok((key, value))
        }
    }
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

    /// `depth` lists nested in each other around a `Null`, as postcard bytes: the
    /// variant index of `List` is 4, the length 1, the innermost `Null` is 0.
    fn nested_list_bytes(depth: usize) -> Vec<u8> {
        let mut bytes = [4u8, 1].repeat(depth);
        bytes.push(0);
        bytes
    }

    fn nested_list(depth: usize) -> AttrValue {
        (0..depth).fold(AttrValue::Null, |inner, _| AttrValue::List(vec![inner]))
    }

    /// Quality Q-HUB-2: a frame of nested lists must be a decode error, not a stack
    /// overflow that aborts the hub.
    #[test]
    fn deeply_nested_attr_value_is_a_decode_error() {
        let bytes = nested_list_bytes(500_000);
        assert!(crate::msg::decode::<AttrValue>(&bytes).is_err());
    }

    #[test]
    fn attr_value_nesting_up_to_the_limit_roundtrips() {
        let value = nested_list(ATTR_MAX_DEPTH);
        let bytes = crate::msg::encode(&value);
        assert_eq!(bytes, nested_list_bytes(ATTR_MAX_DEPTH));
        assert_eq!(crate::msg::decode::<AttrValue>(&bytes), Ok(value));
        assert!(crate::msg::decode::<AttrValue>(&nested_list_bytes(ATTR_MAX_DEPTH + 1)).is_err());
    }

    #[test]
    fn every_attr_value_variant_roundtrips() {
        let value = AttrValue::List(vec![
            AttrValue::Null,
            AttrValue::Bool(true),
            AttrValue::Num(1.5),
            AttrValue::Str("x".into()),
            AttrValue::Map(vec![
                ("a".into(), AttrValue::List(vec![])),
                ("b".into(), AttrValue::Map(vec![])),
            ]),
        ]);
        let bytes = crate::msg::encode(&value);
        assert_eq!(crate::msg::decode::<AttrValue>(&bytes), Ok(value));
    }
}
