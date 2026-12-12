//! The deep link contract (ADR 0073): one set of query parameters that opens floorlight at
//! a room, an entity, a saved view or a page.
//!
//! ```text
//! floorlight://open?room=<room id>&show=<entity>&view=<view name>&page=<3d|dashboard|list|settings>
//! https://<hub>:7420/?room=…&show=…            (the web client reads the same parameters)
//! ```
//!
//! Every parameter is optional; unknown parameters are ignored (the web client's own flags
//! such as `demo` or `lang` live in the same query). Values are percent-decoded and `+`
//! means a space. The parser is pure: the UI resolves the ids against the house and routes.

use std::fmt;

/// The scheme of native deep links (iOS registers it in `Info.plist`).
pub const SCHEME: &str = "floorlight";
/// The only host of a native deep link: `floorlight://open?…`.
pub const OPEN_HOST: &str = "open";
/// Longer links are refused (a notification action never needs more).
pub const MAX_URL_BYTES: usize = 2048;
/// Longer decoded values are refused.
pub const MAX_VALUE_BYTES: usize = 256;

/// The page a deep link opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeepPage {
    /// The 3D view (`3d`).
    Scene3d,
    Dashboard,
    List,
    Settings,
}

impl DeepPage {
    /// The spelling in links.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scene3d => "3d",
            Self::Dashboard => "dashboard",
            Self::List => "list",
            Self::Settings => "settings",
        }
    }

    /// The inverse of [`DeepPage::as_str`] (case-insensitive).
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Scene3d, Self::Dashboard, Self::List, Self::Settings]
            .into_iter()
            .find(|p| p.as_str().eq_ignore_ascii_case(s))
    }
}

/// A parsed deep link. Empty fields were not given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeepLink {
    /// A room id of the house (`room=`).
    pub room: Option<String>,
    /// An entity in its stored spelling (`light.kitchen`, `2:sensor.co2`; `show=`).
    pub show: Option<String>,
    /// The name of a saved view (`view=`).
    pub view: Option<String>,
    /// The page to open (`page=`).
    pub page: Option<DeepPage>,
}

/// Why a link was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepLinkError {
    /// Longer than [`MAX_URL_BYTES`].
    TooLong,
    /// A `floorlight:` link whose host is not `open`.
    UnknownTarget(String),
    /// A URL with a scheme floorlight does not open.
    UnknownScheme(String),
    /// A value is not valid percent-encoded UTF-8 or longer than [`MAX_VALUE_BYTES`].
    BadValue(&'static str),
    /// `show=` is not an entity id (`domain.object_id`, optionally `<source>:` first).
    BadEntity(String),
    /// `page=` is none of `3d`, `dashboard`, `list`, `settings`.
    UnknownPage(String),
}

impl fmt::Display for DeepLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the link is longer than {MAX_URL_BYTES} bytes"),
            Self::UnknownTarget(t) => write!(f, "unknown link target `{t}` (expected `open`)"),
            Self::UnknownScheme(s) => write!(f, "floorlight does not open `{s}:` links"),
            Self::BadValue(k) => write!(f, "the value of `{k}` is malformed or too long"),
            Self::BadEntity(e) => write!(f, "`{e}` is not an entity id"),
            Self::UnknownPage(p) => write!(f, "unknown page `{p}`"),
        }
    }
}

impl std::error::Error for DeepLinkError {}

impl DeepLink {
    /// Parses a native link (`floorlight://open?…`), a web URL (`https://…?…`, only its
    /// query counts) or a bare query (`?room=…` or `room=…`).
    ///
    /// # Errors
    /// See [`DeepLinkError`]; a link with no known parameter is `Ok` and
    /// [`DeepLink::is_empty`].
    pub fn parse(link: &str) -> Result<Self, DeepLinkError> {
        if link.len() > MAX_URL_BYTES {
            return Err(DeepLinkError::TooLong);
        }
        let link = link.trim();
        let query = match split_scheme(link) {
            Some((scheme, rest)) => {
                let (authority, query) = match rest.split_once('?') {
                    Some((a, q)) => (a, q),
                    None => (rest, ""),
                };
                if scheme.eq_ignore_ascii_case(SCHEME) {
                    let host = authority.trim_start_matches("//");
                    let host = host.split(['/', '#']).next().unwrap_or("");
                    if !host.eq_ignore_ascii_case(OPEN_HOST) {
                        return Err(DeepLinkError::UnknownTarget(host.to_owned()));
                    }
                } else if !(scheme.eq_ignore_ascii_case("https")
                    || scheme.eq_ignore_ascii_case("http"))
                {
                    return Err(DeepLinkError::UnknownScheme(scheme.to_owned()));
                }
                query
            }
            None => link.strip_prefix('?').unwrap_or(link),
        };
        let query = query.split('#').next().unwrap_or("");
        Self::parse_query(query)
    }

    /// Parses a query string without the leading `?`.
    ///
    /// # Errors
    /// See [`DeepLink::parse`].
    pub fn parse_query(query: &str) -> Result<Self, DeepLinkError> {
        let mut out = Self::default();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, raw) = pair.split_once('=').unwrap_or((pair, ""));
            let field = match key {
                "room" => "room",
                "show" => "show",
                "view" => "view",
                "page" => "page",
                _ => continue,
            };
            let value = decode(raw).ok_or(DeepLinkError::BadValue(field))?;
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match field {
                "room" => out.room = Some(value.to_owned()),
                "view" => out.view = Some(value.to_owned()),
                "show" => {
                    if !is_entity(value) {
                        return Err(DeepLinkError::BadEntity(value.to_owned()));
                    }
                    out.show = Some(value.to_owned());
                }
                _ => {
                    out.page = Some(
                        DeepPage::parse(value)
                            .ok_or_else(|| DeepLinkError::UnknownPage(value.to_owned()))?,
                    );
                }
            }
        }
        Ok(out)
    }

    /// Whether the link names nothing.
    pub fn is_empty(&self) -> bool {
        self.room.is_none() && self.show.is_none() && self.view.is_none() && self.page.is_none()
    }

    /// The canonical native link (`floorlight://open?…`, fixed parameter order).
    pub fn to_url(&self) -> String {
        format!("{SCHEME}://{OPEN_HOST}?{}", self.to_query())
    }

    /// The canonical query (without `?`), also valid on the web client.
    pub fn to_query(&self) -> String {
        let mut q = String::new();
        let mut push = |k: &str, v: &str| {
            if !q.is_empty() {
                q.push('&');
            }
            q.push_str(k);
            q.push('=');
            encode_into(v, &mut q);
        };
        if let Some(v) = &self.room {
            push("room", v);
        }
        if let Some(v) = &self.show {
            push("show", v);
        }
        if let Some(v) = &self.view {
            push("view", v);
        }
        if let Some(p) = self.page {
            push("page", p.as_str());
        }
        q
    }
}

/// `scheme:rest` if `link` starts with a URL scheme (RFC 3986: a letter, then letters,
/// digits, `+`, `-`, `.`).
fn split_scheme(link: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = link.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some((scheme, rest))
}

/// Percent-decodes `raw` (`+` = space). `None` for a broken escape, invalid UTF-8 or a
/// value longer than [`MAX_VALUE_BYTES`].
fn decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => {
                // exactly two hex digits (`from_str_radix` alone accepts a sign)
                let hex = bytes.get(i + 1..i + 3)?;
                if !hex.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                let hex = std::str::from_utf8(hex).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    if out.len() > MAX_VALUE_BYTES {
        return None;
    }
    String::from_utf8(out).ok()
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
fn encode_into(v: &str, out: &mut String) {
    use fmt::Write;
    for b in v.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

/// `domain.object_id` (lower-case letters, digits, `_`), optionally `<source>:` first.
fn is_entity(v: &str) -> bool {
    let id = match v.split_once(':') {
        Some((n, id)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => id,
        Some(_) => return false,
        None => v,
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    matches!(id.split_once('.'), Some((d, o)) if ok(d) && ok(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(
        room: Option<&str>,
        show: Option<&str>,
        view: Option<&str>,
        page: Option<DeepPage>,
    ) -> DeepLink {
        DeepLink {
            room: room.map(Into::into),
            show: show.map(Into::into),
            view: view.map(Into::into),
            page,
        }
    }

    #[test]
    fn native_link_with_every_parameter() {
        let l = DeepLink::parse(
            "floorlight://open?room=kitchen&show=light.kitchen&view=Ground%20floor&page=3d",
        )
        .unwrap();
        assert_eq!(
            l,
            link(
                Some("kitchen"),
                Some("light.kitchen"),
                Some("Ground floor"),
                Some(DeepPage::Scene3d)
            )
        );
    }

    #[test]
    fn web_url_and_bare_query_give_the_same_link() {
        let want = link(Some("bath"), None, None, Some(DeepPage::Dashboard));
        assert_eq!(
            DeepLink::parse("https://hub.local:7420/?demo&room=bath&page=dashboard").unwrap(),
            want
        );
        assert_eq!(DeepLink::parse("?room=bath&page=dashboard").unwrap(), want);
        assert_eq!(DeepLink::parse("room=bath&page=DASHBOARD").unwrap(), want);
        assert_eq!(
            DeepLink::parse("http://x/p?room=bath&page=dashboard#frag").unwrap(),
            want
        );
    }

    #[test]
    fn plus_and_percent_decode() {
        let l = DeepLink::parse("floorlight://open?view=Upper+floor%C3%A4").unwrap();
        assert_eq!(l.view.as_deref(), Some("Upper floor\u{e4}"));
    }

    /// Review phase-13 nit: an escape takes exactly two hex digits (`%+5` is not 0x05).
    #[test]
    fn escapes_need_two_hex_digits() {
        for bad in ["?view=%+5", "?view=%-1", "?view=%5", "?view=%zz"] {
            assert!(DeepLink::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn unknown_parameters_and_empty_values_are_ignored() {
        let l = DeepLink::parse("floorlight://open?lang=de&room=&x=1&page=list").unwrap();
        assert_eq!(l, link(None, None, None, Some(DeepPage::List)));
        assert!(DeepLink::parse("floorlight://open").unwrap().is_empty());
        assert!(DeepLink::parse("").unwrap().is_empty());
    }

    #[test]
    fn entities_with_a_source_prefix_are_accepted() {
        let l = DeepLink::parse("?show=2%3Asensor.co2_living").unwrap();
        assert_eq!(l.show.as_deref(), Some("2:sensor.co2_living"));
    }

    #[test]
    fn malformed_entities_are_refused() {
        for bad in [
            "kitchen",
            "Light.kitchen",
            "light.",
            ".x",
            "a:light.x",
            "light.k%20x",
        ] {
            assert!(
                matches!(
                    DeepLink::parse_query(&format!("show={bad}")),
                    Err(DeepLinkError::BadEntity(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn unknown_page_and_target_and_scheme_are_errors() {
        assert_eq!(
            DeepLink::parse("?page=editor"),
            Err(DeepLinkError::UnknownPage("editor".into()))
        );
        assert_eq!(
            DeepLink::parse("floorlight://settings?page=3d"),
            Err(DeepLinkError::UnknownTarget("settings".into()))
        );
        assert_eq!(
            DeepLink::parse("javascript:alert(1)?room=x"),
            Err(DeepLinkError::UnknownScheme("javascript".into()))
        );
    }

    #[test]
    fn broken_escapes_and_oversized_input_are_errors() {
        assert_eq!(
            DeepLink::parse("?room=%zz"),
            Err(DeepLinkError::BadValue("room"))
        );
        assert_eq!(
            DeepLink::parse("?room=%"),
            Err(DeepLinkError::BadValue("room"))
        );
        assert_eq!(
            DeepLink::parse("?view=%FF"),
            Err(DeepLinkError::BadValue("view"))
        );
        let long_value = format!("?room={}", "a".repeat(MAX_VALUE_BYTES + 1));
        assert_eq!(
            DeepLink::parse(&long_value),
            Err(DeepLinkError::BadValue("room"))
        );
        let long_url = format!("?room=a&x={}", "b".repeat(MAX_URL_BYTES));
        assert_eq!(DeepLink::parse(&long_url), Err(DeepLinkError::TooLong));
    }

    #[test]
    fn to_url_round_trips() {
        let l = link(
            Some("living room"),
            Some("1:light.desk"),
            Some("Top & more?"),
            Some(DeepPage::Settings),
        );
        let url = l.to_url();
        assert_eq!(
            url,
            "floorlight://open?room=living%20room&show=1%3Alight.desk&view=Top%20%26%20more%3F&page=settings"
        );
        assert_eq!(DeepLink::parse(&url).unwrap(), l);
        assert_eq!(DeepLink::default().to_query(), "");
    }

    #[test]
    fn pages_spell_as_documented() {
        for (p, s) in [
            (DeepPage::Scene3d, "3d"),
            (DeepPage::Dashboard, "dashboard"),
            (DeepPage::List, "list"),
            (DeepPage::Settings, "settings"),
        ] {
            assert_eq!(p.as_str(), s);
            assert_eq!(DeepPage::parse(s), Some(p));
        }
    }

    proptest::proptest! {
        #[test]
        fn any_room_and_view_round_trip(room in "\\PC{1,40}", view in "\\PC{1,40}") {
            let l = DeepLink { room: Some(room.trim().to_owned()), show: None, view: Some(view.trim().to_owned()), page: None };
            proptest::prop_assume!(!room.trim().is_empty() && !view.trim().is_empty());
            proptest::prop_assert_eq!(DeepLink::parse(&l.to_url()).unwrap(), l);
        }
    }
}
