//! Relative links in the Markdown docs point to files that exist (P6.5.2).

use std::path::{Path, PathBuf};

fn md_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            md_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "md") {
            out.push(p);
        }
    }
}

/// `(file, target)` for every relative link `](target)` whose file is missing.
pub fn broken_links(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = vec![root.join("README.md")];
    md_files(&root.join("docs"), &mut files);
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let mut rest = text.as_str();
        while let Some(i) = rest.find("](") {
            let after = &rest[i + 2..];
            let Some(end) = after.find(')') else { break };
            let target = &after[..end];
            rest = &after[end..];
            if target.contains("://")
                || target.starts_with('#')
                || target.starts_with("mailto:")
                || target.contains(' ')
            {
                continue;
            }
            let path = target.split('#').next().unwrap_or("");
            if path.is_empty() {
                continue;
            }
            let full = f.parent().unwrap_or(root).join(path);
            if !full.exists() {
                out.push((f.clone(), target.to_owned()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn docs_links_resolve() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let broken = super::broken_links(&root);
        assert!(broken.is_empty(), "{broken:#?}");
    }
}
