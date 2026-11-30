//! `cargo xtask doc-links`: every relative link in `README.md` and `docs/**/*.md` points
//! at a file or directory that exists (P6.5.2). Web links and pure anchors are skipped.

use std::path::{Path, PathBuf};

/// The relative link targets in `md`, without `#anchor` parts.
pub fn relative_links(md: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in md.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // drop inline code spans
        let mut text = String::new();
        for (i, part) in line.split('`').enumerate() {
            if i % 2 == 0 {
                text.push_str(part);
            }
        }
        let mut rest = text.as_str();
        while let Some(at) = rest.find("](") {
            rest = &rest[at + 2..];
            let Some(end) = rest.find(')') else { break };
            let target = rest[..end].split('#').next().unwrap_or("").trim();
            rest = &rest[end..];
            if target.is_empty() || target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            out.push(target.to_string());
        }
    }
    out
}

/// Every broken link as `file: target`.
pub fn broken(root: &Path) -> Vec<String> {
    let mut files = vec![root.join("README.md")];
    collect_md(&root.join("docs"), &mut files);
    let mut bad = Vec::new();
    for file in files {
        let Ok(md) = std::fs::read_to_string(&file) else {
            continue;
        };
        let dir = file.parent().unwrap_or(root);
        for target in relative_links(&md) {
            if !dir.join(&target).exists() {
                let shown = file.strip_prefix(root).unwrap_or(&file);
                bad.push(format!("{}: {target}", shown.display()));
            }
        }
    }
    bad
}

fn collect_md(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_md(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

/// The `doc-links` command.
pub fn run(root: &Path) -> Result<(), String> {
    let bad = broken(root);
    if bad.is_empty() {
        println!("doc links: all relative links resolve");
        Ok(())
    } else {
        Err(format!("broken links:\n{}", bad.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_relative_links_only() {
        let md = "See [a](docs/a.md), [b](../b.md#part), [web](https://x.y), [top](#top), \
                  ![img](img/p.png) and `[code](not/a/link.md)`.\n```\n[fence](no.md)\n```";
        assert_eq!(relative_links(md), ["docs/a.md", "../b.md", "img/p.png"]);
    }

    #[test]
    fn docs_links_resolve() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let bad = broken(root);
        assert!(bad.is_empty(), "broken links:\n{}", bad.join("\n"));
    }
}
