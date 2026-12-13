//! `cargo xtask i18n-check` (P6.4.1, decision D12): the German and English Fluent files
//! have the same keys, every key the UI asks for exists, count messages use selectors, and
//! no user-facing string literal is passed to egui in `crates/ui/src` (symbols and lines
//! marked `// i18n-ok: <reason>` are allowed).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub file: PathBuf,
    pub line: usize,
    pub what: String,
}

/// The egui calls whose first string literal the user reads.
const CALLS: [&str; 11] = [
    ".label(\"",
    ".button(\"",
    ".heading(\"",
    ".checkbox(",
    ".selectable_label(",
    ".on_hover_text(\"",
    "Window::new(\"",
    "RichText::new(\"",
    "Button::new(\"",
    ".hint_text(\"",
    ".small_button(\"",
];

/// The keys of a Fluent file (messages only, not terms or attributes).
pub fn ftl_keys(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text
        .lines()
        .filter(|l| !l.starts_with([' ', '\t', '#', '-', '.', '[', '*', '}']))
        .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim().to_owned()))
        .filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .collect();
    v.sort();
    v
}

/// Messages with a count variable that do not use a selector.
pub fn counts_without_selector(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(l) = lines.next() {
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        if l.starts_with([' ', '#']) {
            continue;
        }
        let mut body = v.to_owned();
        while let Some(n) = lines.peek() {
            if n.starts_with(' ') {
                body.push_str(n);
                lines.next();
            } else {
                break;
            }
        }
        let counted = ["$n", "$count", "$objects", "$days"].iter().any(|c| {
            body.match_indices(c).any(|(i, _)| {
                let whole = !body[i + c.len()..]
                    .starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_');
                // `label: { $n }` reads as a figure and needs no plural
                let figure = body[..i].trim_end().ends_with(": {");
                whole && !figure
            })
        });
        if counted && !body.contains("->") {
            out.push(k.trim().to_owned());
        }
    }
    out
}

/// A string literal that is fine untranslated: empty, ≤ 2 chars, symbols or digits only,
/// a format placeholder only.
fn harmless(lit: &str) -> bool {
    let t = lit.trim();
    t.chars().count() <= 2
        || t.chars().all(|c| !c.is_alphabetic())
        || t.starts_with('{') && t.ends_with('}')
}

/// The first string literal after `call` on `line`, if any.
fn literal_after<'a>(line: &'a str, call: &str) -> Option<&'a str> {
    let i = line.find(call)? + call.len();
    let rest = &line[i..];
    let rest = if call.ends_with('"') {
        rest
    } else {
        // `.checkbox(&mut x, "…")`: the literal is a later argument
        &rest[rest.find('"')? + 1..]
    };
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Findings in one Rust source file's text.
pub fn check_source(file: &Path, text: &str, keys: &[String]) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut in_tests = false;
    for (n, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            in_tests = true;
        }
        if in_tests || line.contains("// i18n-ok") || line.trim_start().starts_with("//") {
            continue;
        }
        for call in CALLS {
            if let Some(lit) = literal_after(line, call)
                && !harmless(lit)
                && !line.contains(".t(")
                && !line.contains("t_args(")
            {
                out.push(Finding {
                    file: file.to_path_buf(),
                    line: n + 1,
                    what: format!("untranslated `{lit}` in `{}`", call.trim_end_matches('"')),
                });
            }
        }
        // i18n.t("key") / t_args("key", …): the key must exist
        for pat in [".t(\"", ".t_args(\""] {
            let mut rest = line;
            while let Some(i) = rest.find(pat) {
                let after = &rest[i + pat.len()..];
                let Some(end) = after.find('"') else { break };
                let key = &after[..end];
                if !key.contains('{') && keys.binary_search(&key.to_owned()).is_err() {
                    out.push(Finding {
                        file: file.to_path_buf(),
                        line: n + 1,
                        what: format!("unknown key `{key}`"),
                    });
                }
                rest = &after[end..];
            }
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// Every finding in the repository at `root`.
pub fn check(root: &Path) -> Vec<Finding> {
    let mut out = Vec::new();
    // `main.ftl` plus the iOS app's `mobile.ftl` (ADR 0071) of one language, as one text
    let read = |lang: &str| {
        let dir = root.join("crates/ui/i18n").join(lang);
        let main = std::fs::read_to_string(dir.join("main.ftl"))?;
        let mobile = std::fs::read_to_string(dir.join("mobile.ftl"))?;
        Ok::<_, std::io::Error>((dir.join("main.ftl"), format!("{main}\n{mobile}")))
    };
    let (Ok((en_p, en)), Ok((de_p, de))) = (read("en"), read("de")) else {
        out.push(Finding {
            file: root.join("crates/ui/i18n"),
            line: 0,
            what: "the Fluent files are missing".into(),
        });
        return out;
    };
    let (ek, dk) = (ftl_keys(&en), ftl_keys(&de));
    for k in ek.iter().filter(|k| dk.binary_search(k).is_err()) {
        out.push(Finding {
            file: de_p.clone(),
            line: 0,
            what: format!("missing translation `{k}`"),
        });
    }
    for k in dk.iter().filter(|k| ek.binary_search(k).is_err()) {
        out.push(Finding {
            file: en_p.clone(),
            line: 0,
            what: format!("missing English `{k}`"),
        });
    }
    for (p, t) in [(&en_p, &en), (&de_p, &de)] {
        for k in counts_without_selector(t) {
            out.push(Finding {
                file: p.clone(),
                line: 0,
                what: format!("`{k}` counts without a plural selector"),
            });
        }
    }
    let mut files = Vec::new();
    rust_files(&root.join("crates/ui/src"), &mut files);
    // the iOS app's own screens (ADR 0071)
    rust_files(&root.join("crates/mobile/src"), &mut files);
    files.sort();
    for f in files {
        if let Ok(t) = std::fs::read_to_string(&f) {
            out.extend(check_source(&f, &t, &ek));
        }
    }
    out
}

/// The command: prints findings, fails if there are any.
pub fn run(root: &Path) -> Result<(), String> {
    let f = check(root);
    for x in &f {
        println!("{}:{}: {}", x.file.display(), x.line, x.what);
    }
    if f.is_empty() {
        println!("i18n-check: ok");
        Ok(())
    } else {
        Err(format!("{} i18n finding(s)", f.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(k: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = k.iter().map(|s| (*s).to_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn finds_a_literal_label() {
        let f = check_source(Path::new("a.rs"), "    ui.label(\"Hello world\");\n", &[]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 1);
    }

    #[test]
    fn allows_symbols_and_marked_lines() {
        let src = "ui.button(\"✕\");\nui.label(\"12.5\");\nui.label(\"Real text\"); // i18n-ok: a product name\n";
        assert!(check_source(Path::new("a.rs"), src, &[]).is_empty());
    }

    #[test]
    fn finds_unknown_key() {
        let f = check_source(
            Path::new("a.rs"),
            "ui.label(i18n.t(\"nope\"));\n",
            &keys(&["yes"]),
        );
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(
            check_source(
                Path::new("a.rs"),
                "ui.label(i18n.t(\"yes\"));\n",
                &keys(&["yes"])
            )
            .is_empty()
        );
    }

    #[test]
    fn tests_are_not_checked() {
        let src = "#[cfg(test)]\nmod tests { fn x(ui: &mut Ui) { ui.label(\"Some text\"); } }\n";
        assert!(check_source(Path::new("a.rs"), src, &[]).is_empty());
    }

    #[test]
    fn ftl_keys_and_selectors() {
        let ftl = "# c\na = A\nb = { $n ->\n    [one] one\n   *[other] { $n } many\n}\nc = { $n } min ago\nd = Room { $number }\ne = walls: { $n }\n";
        assert_eq!(ftl_keys(ftl), ["a", "b", "c", "d", "e"]);
        assert_eq!(counts_without_selector(ftl), ["c"]);
    }
}
