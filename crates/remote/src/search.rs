//! Searching a remote project with the host's own ripgrep (`rg`): the same query, the matches placed as UTF-16 ranges
//! like the local search's. shortcut: no overlay of unsaved documents, one listing at the end (not streamed), `rg`
//! must be installed on the host (the message says so); add a `grep -rIn` fallback when a host has no ripgrep.
use std::path::PathBuf;

use absinthe_core::host::virtual_path;
use absinthe_search::{FileMatches, LineMatch, Query, Summary};
use serde_json::Value;

use crate::connection::{Connection, shell_quote};

pub fn search_command(root: &str, q: &Query) -> String {
    let mut a: Vec<String> = vec!["rg".into(), "--json".into(), "--no-messages".into()];
    if !q.regex {
        a.push("-F".into());
    }
    a.push(if q.case_sensitive { "-s" } else { "-i" }.into());
    if q.whole_word {
        a.push("-w".into());
    }
    if q.include_ignored {
        a.push("--no-ignore".into());
    }
    for g in &q.include {
        a.extend(["-g".into(), g.clone()]);
    }
    for g in &q.exclude {
        a.extend(["-g".into(), format!("!{g}")]);
    }
    a.extend(["-e".into(), q.pattern.clone(), "--".into(), ".".into()]);
    format!("cd {} && {}", shell_quote(root), a.iter().map(|s| shell_quote(s)).collect::<Vec<_>>().join(" "))
}

/// UTF-16 offset of byte `i` of `s`.
fn utf16_at(s: &str, i: usize) -> u32 {
    s.get(..i.min(s.len())).map_or(0, |p| p.encode_utf16().count() as u32)
}

/// The files of `rg --json`'s output, at most `max` matches.
pub fn parse(host: &str, root: &str, out: &str, max: usize) -> (Vec<FileMatches>, Summary) {
    let mut files: Vec<FileMatches> = Vec::new();
    let mut summary = Summary::default();
    for line in out.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] != "match" {
            continue;
        }
        let d = &v["data"];
        let (Some(path), Some(text), Some(n)) = (d["path"]["text"].as_str(), d["lines"]["text"].as_str(), d["line_number"].as_u64()) else { continue };
        if summary.matches >= max {
            summary.truncated = true;
            break;
        }
        let text = text.trim_end_matches(['\n', '\r']);
        let ranges: Vec<(u32, u32)> = d["submatches"].as_array().map_or_else(Vec::new, |s| s.iter().filter_map(|m| Some((utf16_at(text, m["start"].as_u64()? as usize), utf16_at(text, m["end"].as_u64()? as usize)))).collect());
        summary.matches += ranges.len().max(1);
        let Ok(abs) = virtual_path(host, &format!("{root}/{}", path.trim_start_matches("./"))) else { continue };
        let abs = abs.display().to_string();
        let lm = LineMatch { line: (n as u32).saturating_sub(1), text: text.chars().take(absinthe_search::MAX_LINE_CHARS).collect(), ranges };
        match files.last_mut().filter(|f| f.path == abs) {
            Some(f) => f.matches.push(lm),
            None => files.push(FileMatches { path: abs, matches: vec![lm] }),
        }
    }
    summary.files = files.len();
    (files, summary)
}

pub async fn search(conn: &Connection, host: &str, root: &str, q: &Query) -> Result<(Vec<FileMatches>, Summary), String> {
    let out = conn.exec(&search_command(root, q)).await.map_err(|e| e.to_string())?;
    // rg: 0 matches, 1 none, 2 error (a bad regex still prints matches of the rest).
    match out.code {
        Some(127) => Err("ripgrep (rg) n'est pas installé sur l'hôte distant : la recherche en a besoin.".into()),
        Some(2) if out.stdout.is_empty() => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        _ => Ok(parse(host, root, &out.stdout_text(), q.max_matches)),
    }
}

/// Every file of the project the way ripgrep sees it (`.gitignore` applied, hidden files left out), from the root.
pub async fn files(conn: &Connection, root: &str) -> Result<Vec<String>, String> {
    let out = conn.exec(&format!("cd {} && rg --files --no-messages", shell_quote(root))).await.map_err(|e| e.to_string())?;
    if out.code == Some(127) {
        return Err("ripgrep (rg) n'est pas installé sur l'hôte distant.".into());
    }
    Ok(out.stdout_text().lines().map(|l| l.trim_start_matches("./").to_string()).collect())
}

pub fn root_path(host: &str, root: &str) -> Option<PathBuf> {
    virtual_path(host, root).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_has_the_query_flags() {
        let q = Query { pattern: "a b".into(), whole_word: true, include: vec!["*.rs".into()], exclude: vec!["tests/".into()], ..Default::default() };
        assert_eq!(search_command("/srv/x", &q), "cd /srv/x && rg --json --no-messages -F -i -w -g '*.rs' -g '!tests/' -e 'a b' -- .");
    }

    #[test]
    fn parse_places_matches_in_utf16() {
        let out = r#"{"type":"begin","data":{}}
{"type":"match","data":{"path":{"text":"./src/a.rs"},"lines":{"text":"é😀 foo\n"},"line_number":3,"submatches":[{"match":{"text":"foo"},"start":7,"end":10}]}}
{"type":"match","data":{"path":{"text":"./src/a.rs"},"lines":{"text":"foo\n"},"line_number":9,"submatches":[{"match":{"text":"foo"},"start":0,"end":3}]}}
{"type":"summary","data":{}}"#;
        let (files, s) = parse("vps", "/srv/x", out, 100);
        assert_eq!((files.len(), s.files, s.matches), (1, 1, 2));
        assert_eq!(files[0].matches[0], LineMatch { line: 2, text: "é😀 foo".into(), ranges: vec![(4, 7)] });
        assert_eq!(parse("vps", "/srv/x", out, 1).1.truncated, true);
    }
}
