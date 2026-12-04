//! « Remplacer » (conception §4): the chosen matches, checked again on the file's current text, become text edits.
use serde::Serialize;

use crate::query::{Pattern, Query, QueryError};

/// A replacement on one line; `start` / `end` in UTF-16 units (LSP positions, as `LineMatch::ranges`).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    pub line: u32,
    pub start: u32,
    pub end: u32,
    pub new_text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReplaceError {
    Query(QueryError),
    /// A chosen match is no longer in the text: the file changed since the search.
    Changed,
}

impl std::fmt::Display for ReplaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplaceError::Query(e) => e.fmt(f),
            ReplaceError::Changed => f.write_str("le fichier a changé depuis la recherche"),
        }
    }
}

/// The edits replacing the matches of `text` that start at `selected` (0-based line, UTF-16 column), in order. In
/// regex mode `$1` / `${name}` take the match's groups (`$$`: a dollar). Any selected match missing → `Changed`.
pub fn plan_replace(text: &str, q: &Query, selected: &[(u32, u32)], replacement: &str) -> Result<Vec<TextEdit>, ReplaceError> {
    let pattern = Pattern::new(q).map_err(ReplaceError::Query)?;
    let mut wanted: Vec<(u32, u32)> = selected.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let mut edits = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let n = n as u32;
        if wanted.binary_search_by(|&(l, _)| l.cmp(&n)).is_err() {
            continue;
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        for f in pattern.find(line) {
            if wanted.binary_search(&(n, f.start)).is_err() {
                continue;
            }
            let new_text = if q.regex {
                let mut out = String::new();
                f.caps.expand(replacement, &mut out);
                out
            } else {
                replacement.to_string()
            };
            edits.push(TextEdit { line: n, start: f.start, end: f.end, new_text });
        }
    }
    if edits.len() != wanted.len() {
        return Err(ReplaceError::Changed);
    }
    Ok(edits)
}
