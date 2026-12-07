//! What the user asks for (`Query`), and the two matchers made from it: grep-regex's, which finds the lines fast, and
//! `regex`'s, which places each match in its line and expands `$1` — one definition, so replacing finds exactly what
//! searching showed.
use absinthe_i18n::tr;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use regex::{Captures, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// Most matches a search reports by default (conception §4).
pub const MAX_MATCHES: usize = 10_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub pattern: String,
    /// `false`: the pattern is literal text.
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// Globs (gitignore syntax, relative to the root): only the files they match.
    pub include: Vec<String>,
    /// Globs left out (`src/`: a folder).
    pub exclude: Vec<String>,
    /// Also the files `.gitignore` / `.ignore` leave out (hidden files never).
    pub include_ignored: bool,
    pub max_matches: usize,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            regex: false,
            case_sensitive: false,
            whole_word: false,
            include: Vec::new(),
            exclude: Vec::new(),
            include_ignored: false,
            max_matches: MAX_MATCHES,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum QueryError {
    Regex(String),
    Glob(String),
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueryError::Regex(e) => write!(f, "{}", tr!("rs.search.query.invalid_regular_expression", e = e)),
            QueryError::Glob(e) => write!(f, "{}", tr!("rs.search.query.invalid_file_pattern", e = e)),
        }
    }
}

impl std::error::Error for QueryError {}

/// The query's pattern, compiled once per search.
pub struct Pattern {
    re: Regex,
    whole_word: bool,
}

/// A match in a line: its captures, and its place in UTF-16 units (LSP positions, JavaScript strings).
pub struct Found<'t> {
    pub caps: Captures<'t>,
    pub start: u32,
    pub end: u32,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

impl Pattern {
    pub fn new(q: &Query) -> Result<Pattern, QueryError> {
        let source = if q.regex { q.pattern.clone() } else { regex::escape(&q.pattern) };
        let re = RegexBuilder::new(&source).case_insensitive(!q.case_sensitive).build().map_err(|e| QueryError::Regex(e.to_string()))?;
        Ok(Pattern { re, whole_word: q.whole_word })
    }

    /// grep-regex's matcher for the same pattern: finds candidate lines (a word match is checked by `find`). A pattern
    /// that would match a line end is refused: searches are line by line.
    pub fn line_matcher(q: &Query) -> Result<RegexMatcher, QueryError> {
        RegexMatcherBuilder::new()
            .case_insensitive(!q.case_sensitive)
            .fixed_strings(!q.regex)
            .line_terminator(Some(b'\n'))
            .ban_byte(Some(b'\0'))
            .build(&q.pattern)
            .map_err(|e| QueryError::Regex(e.to_string()))
    }

    /// The matches of `line` (without its line end), in order; empty matches are not matches. A match refused as a
    /// whole word does not hide one starting inside it (`a a` in `ba a a`): the search goes on from its next character.
    pub fn find<'t>(&self, line: &'t str) -> Vec<Found<'t>> {
        let (mut byte, mut unit, mut at) = (0, 0, 0);
        let mut found = Vec::new();
        while let Some(caps) = self.re.captures_at(line, at) {
            let m = caps.get(0).expect("group 0 always matches");
            let refused = m.is_empty()
                || (self.whole_word && (line[..m.start()].chars().next_back().is_some_and(is_word) || line[m.end()..].chars().next().is_some_and(is_word)));
            if refused {
                match line[m.start()..].chars().next() {
                    Some(c) => at = m.start() + c.len_utf8(),
                    None => break,
                }
                continue;
            }
            unit += utf16_len(&line[byte..m.start()]);
            let start = unit;
            unit += utf16_len(m.as_str());
            byte = m.end();
            at = m.end();
            found.push(Found { caps, start, end: unit });
        }
        found
    }
}

/// A line break other than `\n` and `\r\n`, which the core's documents also take as one (ropey's `unicode_lines`).
fn other_break(c: char) -> bool {
    matches!(c, '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The lines of `text` as the core's documents number them (ropey: `\n`, `\r\n`, a lone `\r`, VT, FF, NEL, U+2028,
/// U+2029), without their break: the positions of the search are the ones `apply_workspace_edit` applies.
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\n' || other_break(c) {
            lines.push(&text[start..i]);
            start = i + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
                chars.next();
                start += 1;
            }
        }
    }
    lines.push(&text[start..]);
    lines
}

/// Whether `text` has a line break `split_lines` sees and grep (`\n` only) does not.
pub fn has_other_breaks(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if other_break(c) && !(c == '\r' && chars.peek() == Some(&'\n')) {
            return true;
        }
    }
    false
}
