//! Fluent localisation (SPEC §11): German and English, `.ftl` files embedded at build time.

use std::borrow::Cow;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

const EN: &str = include_str!("../i18n/en/main.ftl");
const DE: &str = include_str!("../i18n/de/main.ftl");

/// The supported UI languages.
pub const LANGUAGES: [&str; 2] = ["en", "de"];

/// Picks the UI language from a locale string such as `de_DE.UTF-8` or `en-US`.
/// Anything that is not German falls back to English.
pub fn language_from_locale(locale: &str) -> &'static str {
    let lang = locale
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if lang == "de" { "de" } else { "en" }
}

/// Translated strings for one language, with English as the fallback per message.
pub struct I18n {
    lang: &'static str,
    primary: FluentBundle<FluentResource>,
    fallback: Option<FluentBundle<FluentResource>>,
}

fn bundle(lang: &str, src: &'static str) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = lang.parse().expect("built-in language ids are valid");
    let mut b = FluentBundle::new(vec![id]);
    // egui renders the Unicode isolation marks as boxes
    b.set_use_isolating(false);
    let res = FluentResource::try_new(src.to_owned()).expect("built-in .ftl files parse");
    b.add_resource(res)
        .expect("built-in .ftl files have no duplicate keys");
    b
}

impl I18n {
    /// `"de"` or `"en"`; anything else means English.
    pub fn new(lang: &str) -> Self {
        if lang == "de" {
            Self {
                lang: "de",
                primary: bundle("de", DE),
                fallback: Some(bundle("en", EN)),
            }
        } else {
            Self {
                lang: "en",
                primary: bundle("en", EN),
                fallback: None,
            }
        }
    }

    pub fn lang(&self) -> &'static str {
        self.lang
    }

    /// Whether a language has `key`.
    pub fn has(&self, key: &str) -> bool {
        std::iter::once(&self.primary)
            .chain(self.fallback.as_ref())
            .any(|b| b.has_message(key))
    }

    /// A message that is either a Fluent key or a technical error text (P6.4.1): keys are
    /// translated, other texts are shown inside the localised "error" frame.
    pub fn message(&self, msg: &str) -> String {
        if self.has(msg) {
            self.t(msg).into_owned()
        } else {
            let mut args = FluentArgs::new();
            args.set("detail", msg.to_owned());
            self.t_args("error-detail", Some(&args)).into_owned()
        }
    }

    /// A server's message (phase 6 review I5): its key with its arguments.
    pub fn notice(&self, n: &floorlight_protocol::Notice) -> String {
        let mut args = FluentArgs::new();
        for (k, v) in &n.args {
            args.set(k.to_string(), v.to_string());
        }
        self.t_args(&n.key, Some(&args)).into_owned()
    }

    /// The message for `key`; the key itself when no language has it.
    pub fn t<'a>(&'a self, key: &'a str) -> Cow<'a, str> {
        self.t_args(key, None)
    }

    /// The message for `key` with arguments.
    pub fn t_args<'a>(&'a self, key: &'a str, args: Option<&FluentArgs<'_>>) -> Cow<'a, str> {
        for b in std::iter::once(&self.primary).chain(self.fallback.as_ref()) {
            if let Some(pattern) = b.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let s = b.format_pattern(pattern, args, &mut errors);
                if !errors.is_empty() {
                    tracing::warn!(key, ?errors, "Fluent formatting errors");
                }
                // a plain message stays borrowed from the bundle: no allocation (Q-UIX-1)
                return s;
            }
        }
        tracing::warn!(key, lang = self.lang, "missing translation");
        Cow::Borrowed(key)
    }
}

/// The message ids of an `.ftl` source, sorted: every line that starts with an
/// identifier followed by `=` (the files use no multi-line messages or terms).
fn keys(src: &'static str) -> Vec<String> {
    let mut keys: Vec<String> = src
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
        .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim().to_owned()))
        .collect();
    keys.sort();
    keys
}

/// The message ids of the built-in English resource.
pub fn english_keys() -> Vec<String> {
    keys(EN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 6 plan, Task 6.4.1: keys are translated, error texts get a localised frame.
    #[test]
    fn messages_are_keys_or_framed_errors() {
        let de = I18n::new("de");
        assert_eq!(de.message("room-not-closed"), de.t("room-not-closed"));
        assert!(
            de.message("disk full")
                .starts_with("Etwas ist schiefgegangen")
        );
        assert!(de.has("settings-title") && !de.has("no-such-key"));
    }

    /// Quality Q-UIX-1: a plain message is borrowed from the bundle, not copied (most
    /// calls run every frame).
    #[test]
    fn plain_messages_do_not_allocate() {
        let en = I18n::new("en");
        assert!(matches!(en.t("settings-title"), Cow::Borrowed(_)));
        assert!(matches!(en.t("no-such-key"), Cow::Borrowed("no-such-key")));
    }

    #[test]
    fn plural_messages_choose_by_count() {
        let en = I18n::new("en");
        let n = |v: i64| {
            let mut a = FluentArgs::new();
            a.set("n", v);
            en.t_args("devices-days-ago", Some(&a)).into_owned()
        };
        assert_eq!(n(1), "yesterday");
        assert_eq!(n(3), "3 days ago");
    }

    #[test]
    fn de_and_en_have_same_keys() {
        assert_eq!(keys(DE), keys(EN));
        assert!(keys(EN).contains(&"conn-reconnecting".to_owned()));
    }

    #[test]
    fn missing_key_falls_back_to_key_name() {
        assert_eq!(I18n::new("de").t("no-such-key"), "no-such-key");
        assert_eq!(I18n::new("en").t("no-such-key"), "no-such-key");
    }

    #[test]
    fn german_and_english_differ() {
        assert_eq!(I18n::new("de").t("hud-gpu"), "GPU-Speicher");
        assert_eq!(I18n::new("en").t("hud-gpu"), "GPU memory");
        assert_eq!(I18n::new("fr").lang(), "en");
    }

    #[test]
    fn arguments_are_formatted_without_isolation_marks() {
        let mut args = FluentArgs::new();
        args.set("attempt", 3);
        let s = I18n::new("en")
            .t_args("conn-reconnecting", Some(&args))
            .into_owned();
        assert_eq!(s, "Connection lost. Reconnecting (attempt 3) …");
    }

    #[test]
    fn locale_detection() {
        assert_eq!(language_from_locale("de_DE.UTF-8"), "de");
        assert_eq!(language_from_locale("de-AT"), "de");
        assert_eq!(language_from_locale("en_US.UTF-8"), "en");
        assert_eq!(language_from_locale("C"), "en");
        assert_eq!(language_from_locale(""), "en");
    }
}
