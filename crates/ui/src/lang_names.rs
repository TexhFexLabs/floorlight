//! Names for the language codes TTS engines list (`de-DE`, `en-us`, `sr-Latn-RS`), in
//! the UI language, and the order the voice picker shows them in (1.2.1).

use crate::lang_names_gen::{LANGUAGES, REGIONS, SCRIPTS};

/// The languages the picker lists first, most used first.
pub const COMMON: [&str; 7] = ["en", "de", "fr", "es", "it", "nl", "pt"];

fn lookup<'a>(table: &'a [(&str, &'a str, &'a str)], code: &str, de: bool) -> Option<&'a str> {
    table
        .binary_search_by(|(c, _, _)| (*c).cmp(code))
        .ok()
        .map(|i| if de { table[i].2 } else { table[i].1 })
}

/// The name of `code` in the UI language `ui` (`de` or `en`): "German (Germany)",
/// "Deutsch (Österreich)", "Serbian (Latin, Serbia)". Unknown parts stay as written; an
/// unknown language gives the code itself.
pub fn display(code: &str, ui: &str) -> String {
    let de = ui == "de";
    let mut parts = code.split(['-', '_']).filter(|p| !p.is_empty());
    let Some(base) = parts.next() else {
        return code.to_owned();
    };
    let Some(name) = lookup(LANGUAGES, &base.to_ascii_lowercase(), de) else {
        return code.to_owned();
    };
    let mut extra: Vec<String> = Vec::new();
    for p in parts {
        let known = match p.len() {
            4 if p.bytes().all(|b| b.is_ascii_alphabetic()) => {
                let mut s = p.to_ascii_lowercase();
                s[..1].make_ascii_uppercase();
                lookup(SCRIPTS, &s, de)
            }
            2 if p.bytes().all(|b| b.is_ascii_alphabetic()) => {
                let up = p.to_ascii_uppercase();
                // Google lists `en-uk`
                let up = if up == "UK" { "GB".to_owned() } else { up };
                lookup(REGIONS, &up, de)
            }
            _ => None,
        };
        extra.push(known.map_or_else(|| p.to_owned(), str::to_owned));
    }
    if extra.is_empty() {
        name.to_owned()
    } else {
        format!("{name} ({})", extra.join(", "))
    }
}

/// The picker's order of `codes`: one entry for each [`COMMON`] language the engine
/// speaks (its usual country), then every other code by name.
pub fn ordered(codes: &[Box<str>], ui: &str) -> (Vec<usize>, Vec<usize>) {
    let mut top = Vec::new();
    for lang in COMMON {
        if let Some(code) = floorlight_core::announce::voice_language(lang, Some(codes))
            && let Some(i) = codes.iter().position(|c| *c == code)
        {
            top.push(i);
        }
    }
    let names: Vec<String> = codes.iter().map(|c| sort_key(&display(c, ui))).collect();
    let mut rest: Vec<usize> = (0..codes.len()).filter(|i| !top.contains(i)).collect();
    rest.sort_by(|&a, &b| {
        names[a]
            .cmp(&names[b])
            .then_with(|| codes[a].cmp(&codes[b]))
    });
    (top, rest)
}

/// `true` if `query` (any case) is part of the name of `code` in English or German, or
/// of the code itself.
pub fn matches(code: &str, query: &str) -> bool {
    let q = sort_key(query.trim());
    q.is_empty()
        || sort_key(code).contains(&q)
        || sort_key(&display(code, "en")).contains(&q)
        || sort_key(&display(code, "de")).contains(&q)
}

/// Lower case with German umlauts folded, so "Österreich" sorts with "O".
fn sort_key(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ä' | 'á' | 'à' | 'â' => 'a',
            'ö' | 'ó' | 'ò' | 'ô' => 'o',
            'ü' | 'ú' | 'ù' | 'û' => 'u',
            'é' | 'è' | 'ê' => 'e',
            'í' | 'ì' | 'î' => 'i',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[&str]) -> Vec<Box<str>> {
        list.iter().map(|&c| c.into()).collect()
    }

    #[test]
    fn names_read_like_words() {
        assert_eq!(display("de-DE", "en"), "German (Germany)");
        assert_eq!(display("de-AT", "de"), "Deutsch (Österreich)");
        assert_eq!(display("de", "de"), "Deutsch");
        assert_eq!(display("en-us", "en"), "English (United States)");
        assert_eq!(display("en-uk", "en"), "English (United Kingdom)");
        assert_eq!(display("sr-Latn-RS", "en"), "Serbian (Latin, Serbia)");
        assert_eq!(display("zh-CN-henan", "en"), "Chinese (China, henan)");
        assert_eq!(display("iw", "en"), "Hebrew");
        assert_eq!(display("xx-YY", "en"), "xx-YY");
    }

    #[test]
    fn tables_are_sorted_for_the_binary_search() {
        for t in [LANGUAGES, REGIONS, SCRIPTS] {
            assert!(t.windows(2).all(|w| w[0].0 < w[1].0));
        }
    }

    /// The seven common languages first (their usual country), the rest by name.
    #[test]
    fn common_languages_lead_the_list() {
        let list = codes(&[
            "sv-SE", "de-AT", "de-DE", "en-GB", "en-US", "fr-FR", "af-ZA",
        ]);
        let (top, rest) = ordered(&list, "en");
        let names = |ix: &[usize]| ix.iter().map(|&i| &*list[i]).collect::<Vec<_>>();
        assert_eq!(names(&top), ["en-US", "de-DE", "fr-FR"]);
        assert_eq!(names(&rest), ["af-ZA", "en-GB", "de-AT", "sv-SE"]);
    }

    #[test]
    fn search_finds_names_in_both_languages_and_codes() {
        assert!(matches("de-AT", "österr"));
        assert!(matches("de-AT", "austria"));
        assert!(matches("de-AT", "DE-at"));
        assert!(matches("de-AT", "osterreich"));
        assert!(!matches("de-AT", "french"));
        assert!(matches("de-AT", "  "));
    }
}
