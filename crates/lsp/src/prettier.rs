//! « Formater » with the project's Prettier when it has a Prettier configuration (conception §8): the core runs
//! `node <project>/node_modules/prettier/bin/prettier.cjs --stdin-filepath <file>` and answers the window's
//! `textDocument/formatting` with the lines that changed, which the editor applies (undoable) like a server's edits.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

const CONFIGS: [&str; 18] = [
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.json5",
    ".prettierrc.yaml",
    ".prettierrc.yml",
    ".prettierrc.toml",
    ".prettierrc.js",
    ".prettierrc.cjs",
    ".prettierrc.mjs",
    ".prettierrc.ts",
    ".prettierrc.cts",
    ".prettierrc.mts",
    "prettier.config.js",
    "prettier.config.cjs",
    "prettier.config.mjs",
    "prettier.config.ts",
    "prettier.config.cts",
    "prettier.config.mts",
];

fn has_config(dir: &Path) -> bool {
    CONFIGS.iter().any(|c| dir.join(c).is_file())
        || std::fs::read(dir.join("package.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|p| p.get("prettier").is_some())
}

/// What Prettier formats (a `.rs` or `.toml` stays with its server).
const EXTENSIONS: [&str; 19] = ["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "json", "jsonc", "json5", "css", "scss", "less", "html", "htm", "vue", "yaml", "yml"];

/// The project's `prettier.cjs` for `file`, if Prettier formats its language and a Prettier configuration (a
/// `.prettierrc*`, `prettier.config.*`, or a `"prettier"` key in a `package.json`) lies between the file and the
/// project root. Reads the disk. Never in a project not `trusted` (restricted mode): its Prettier is its code.
pub fn find(project: &Path, file: &Path, trusted: bool) -> Option<PathBuf> {
    if !trusted {
        return None;
    }
    let ext = file.extension()?.to_str()?.to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let dirs: Vec<&Path> = file.ancestors().skip(1).take_while(|d| d.starts_with(project)).collect();
    if !dirs.iter().any(|d| has_config(d)) {
        return None;
    }
    dirs.iter().map(|d| d.join("node_modules").join("prettier").join("bin").join("prettier.cjs")).find(|p| p.is_file())
}

// shortcut: a table of `old × new` lines, at most this many cells (16 MB); a bigger change is one edit.
const MAX_CELLS: usize = 4_000_000;

/// Pairs of differing line ranges `(old_from, old_to, new_from, new_to)`, by longest common subsequence.
fn hunks(a: &[&str], b: &[&str]) -> Vec<(usize, usize, usize, usize)> {
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > MAX_CELLS {
        return vec![(0, n, 0, m)];
    }
    let w = m + 1;
    let mut t = vec![0u32; (n + 1) * w]; // t[i][j]: common lines of a[i..] and b[j..]
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
        }
    }
    let (mut out, mut i, mut j, mut start) = (Vec::new(), 0, 0, (0, 0));
    while i < n && j < m {
        if a[i] == b[j] {
            if start != (i, j) {
                out.push((start.0, i, start.1, j));
            }
            i += 1;
            j += 1;
            start = (i, j);
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if start != (n, m) {
        out.push((start.0, n, start.1, m));
    }
    out
}

/// LSP `TextEdit`s turning `old` (the core's text, LF) into `new`, whole lines: the unchanged lines (and a cursor on
/// them) stay put. `new`'s CRLF become LF (`endOfLine: "crlf"`): the file gets its line ends back when saved.
pub fn edits(old: &str, new: &str) -> Vec<Value> {
    let new = new.replace("\r\n", "\n");
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    // Trimmed before the table: a formatter changes few lines of a long file.
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let s = a[p..].iter().rev().zip(b[p..].iter().rev()).take_while(|(x, y)| x == y).count();
    // Line `l` of `old` as a position; past the last line when the text has no final line end: the end of the text.
    let pos = |l: usize| match a.last() {
        Some(last) if l == a.len() && !last.ends_with('\n') => json!({ "line": l - 1, "character": last.encode_utf16().count() }),
        _ => json!({ "line": l, "character": 0 }),
    };
    hunks(&a[p..a.len() - s], &b[p..b.len() - s])
        .into_iter()
        .map(|(af, at, bf, bt)| json!({ "range": { "start": pos(p + af), "end": pos(p + at) }, "newText": b[p + bf..p + bt].concat() }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `edits` applied to `old`, as an editor would (positions in lines; UTF-16 = bytes in these ASCII tests).
    fn apply(old: &str, edits: &[Value]) -> String {
        let starts: Vec<usize> = std::iter::once(0).chain(old.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let at = |p: &Value| starts[p["line"].as_u64().unwrap() as usize] + p["character"].as_u64().unwrap() as usize;
        let mut out = old.to_string();
        for e in edits.iter().rev() {
            out.replace_range(at(&e["range"]["start"])..at(&e["range"]["end"]), e["newText"].as_str().unwrap());
        }
        out
    }

    #[test]
    fn edits_touch_only_changed_lines() {
        let old = "const a = 1\nconst b = 'x'\nkeep\nlet c=2\n";
        let new = "const a = 1;\nconst b = \"x\";\nkeep\nlet c = 2;\n";
        let e = edits(old, new);
        assert_eq!(e.len(), 2, "the unchanged line splits the change: {e:?}");
        assert_eq!(e[1]["range"], json!({ "start": { "line": 3, "character": 0 }, "end": { "line": 4, "character": 0 } }));
        assert_eq!(apply(old, &e), new);
        for (old, new) in [("a\nb", "a\nb\n"), ("a", "b"), ("", "x\n"), ("x\ny\n", ""), ("a\nb\nc\n", "a\nc\n"), ("same\n", "same\n")] {
            assert_eq!(apply(old, &edits(old, new)), new, "{old:?} → {new:?}");
        }
        assert!(edits("same\n", "same\n").is_empty());
        assert!(edits("a\nb\n", "a\r\nb\r\n").is_empty(), "CRLF from Prettier: nothing changed");
        assert_eq!(edits("a\nb\n", "a\r\nB\r\n").len(), 1, "only the changed line");
    }

    #[test]
    fn prettier_needs_a_configuration_and_the_package() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join("src").join("a.ts");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let cjs = root.join("node_modules").join("prettier").join("bin").join("prettier.cjs");
        std::fs::create_dir_all(cjs.parent().unwrap()).unwrap();
        std::fs::write(&cjs, "").unwrap();
        assert_eq!(find(root, &file, true), None, "installed but not configured: the server formats");
        std::fs::write(root.join("package.json"), r#"{ "prettier": { "semi": false } }"#).unwrap();
        assert_eq!(find(root, &file, true), Some(cjs.clone()));
        std::fs::remove_file(root.join("package.json")).unwrap();
        std::fs::write(root.join("src").join(".prettierrc"), "{}").unwrap();
        assert_eq!(find(root, &file, true), Some(cjs));
        assert_eq!(find(root, &root.join("src").join("main.rs"), true), None, "not a Prettier language");
        assert_eq!(find(&root.join("src"), &file, true), None, "the package is outside the project");
    }
}
