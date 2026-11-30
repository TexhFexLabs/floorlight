//! Shared parts of the poll sources (P7.5, decision D9): errors, the body size limit,
//! slugs and the synthetic entity builder. Sans-io: the host fetches, these parse.

use std::fmt;

use floorlight_protocol::{AttrValue, Attributes, EntityDiff, EntityRef, EntityState, SourceId};
use serde_json::Value;

/// Bodies larger than this are refused before parsing.
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Why a poll response could not be turned into entities.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SourceError {
    /// Not JSON, or not the expected shape.
    Json(String),
    /// The service answered with an error.
    Api(String),
    /// The body is larger than [`MAX_BODY_BYTES`].
    TooLarge,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(m) => write!(f, "unexpected response: {m}"),
            Self::Api(m) => write!(f, "service error: {m}"),
            Self::TooLarge => write!(f, "response larger than {MAX_BODY_BYTES} bytes"),
        }
    }
}

impl std::error::Error for SourceError {}

/// An entity object id from free text: lowercase ASCII letters and digits, every run of
/// anything else becomes one `_`, no leading or trailing `_`.
pub fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// Checks the size and parses the body.
pub(crate) fn json(body: &str) -> Result<Value, SourceError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(SourceError::TooLarge);
    }
    serde_json::from_str(body).map_err(|e| SourceError::Json(e.to_string()))
}

pub(crate) fn shape(what: &str) -> SourceError {
    SourceError::Json(format!("missing or malformed {what}"))
}

/// A number as an entity state; `None` for NaN and infinities.
pub(crate) fn num_state(v: f64) -> Option<String> {
    v.is_finite().then(|| format!("{v}"))
}

pub(crate) fn s(v: &str) -> AttrValue {
    AttrValue::Str(v.into())
}

/// A full synthetic entity. `attrs` need not be sorted.
pub(crate) fn entity(
    source: SourceId,
    id: &str,
    state: &str,
    mut attrs: Vec<(&str, AttrValue)>,
    now_s: f64,
) -> EntityDiff {
    attrs.sort_by(|a, b| a.0.cmp(b.0));
    attrs.dedup_by(|a, b| a.0 == b.0);
    let attributes: Attributes = attrs.into_iter().map(|(k, v)| (k.into(), v)).collect();
    EntityDiff::Add {
        id: EntityRef::new(source, id),
        state: EntityState {
            state: state.into(),
            attributes,
            last_changed: now_s,
            last_updated: now_s,
        },
    }
}

/// Sorts by entity id and makes ids unique (`_2`, `_3`, … for repeats), so the output
/// does not depend on the order the service listed things in.
pub(crate) fn finish(mut diffs: Vec<EntityDiff>) -> Vec<EntityDiff> {
    diffs.sort_by(|a, b| a.id().id.as_str().cmp(b.id().id.as_str()));
    let mut seen: Vec<String> = Vec::with_capacity(diffs.len());
    for d in &mut diffs {
        let EntityDiff::Add { id, .. } = d else {
            continue;
        };
        let base = id.id.as_str().to_owned();
        let mut unique = base.clone();
        let mut n = 2;
        while seen.contains(&unique) {
            unique = format!("{base}_{n}");
            n += 1;
        }
        if unique != base {
            *id = EntityRef::new(id.source, &unique);
        }
        seen.push(unique);
    }
    diffs
}

/// Percent-encodes everything but the RFC 3986 unreserved characters.
pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_collapses_and_trims() {
        assert_eq!(slug("Home Assistant"), "home_assistant");
        assert_eq!(slug("/srv//data/"), "srv_data");
        assert_eq!(slug("/"), "");
        assert_eq!(slug("Größe 1"), "gr_e_1");
        assert_eq!(slug("nas:9100"), "nas_9100");
    }

    #[test]
    fn finish_makes_ids_unique() {
        let d = |id| entity(SourceId(1), id, "1", vec![], 0.0);
        let out = finish(vec![d("sensor.b"), d("sensor.a"), d("sensor.a")]);
        let ids: Vec<&str> = out.iter().map(|d| d.id().id.as_str()).collect();
        assert_eq!(ids, vec!["sensor.a", "sensor.a_2", "sensor.b"]);
    }

    #[test]
    fn non_finite_numbers_have_no_state() {
        assert_eq!(num_state(f64::NAN), None);
        assert_eq!(num_state(f64::INFINITY), None);
        assert_eq!(num_state(2.5).as_deref(), Some("2.5"));
    }
}
