//! Searching the project (conception phase 3 §4): ripgrep's engine — `ignore` walks the local disk in parallel
//! (`.gitignore`, `.ignore`, hidden files left out), `grep-searcher` reads each file (binary files skipped at their
//! first NUL byte) — with the open documents' text searched instead of the disk. No Tauri dependency.
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use grep_regex::RegexMatcher;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkFinish, SinkMatch};
use ignore::overrides::OverrideBuilder;
use ignore::{WalkBuilder, WalkState};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

pub mod files_index;
pub mod query;
pub mod replace;

pub use query::{Query, QueryError, MAX_MATCHES};
pub use replace::{plan_replace, ReplaceError, TextEdit};

use query::Pattern;

/// Longest line text sent for display, in characters (conception §4); ranges stay those of the whole line.
pub const MAX_LINE_CHARS: usize = 2_000;

/// A line with matches: 0-based, its text without line end (cut at `MAX_LINE_CHARS`), the matches in UTF-16 units.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LineMatch {
    pub line: u32,
    pub text: String,
    pub ranges: Vec<(u32, u32)>,
}

/// A file's matches; `path` is absolute.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileMatches {
    pub path: String,
    pub matches: Vec<LineMatch>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Summary {
    pub files: usize,
    pub matches: usize,
    /// Stopped at `Query::max_matches`.
    pub truncated: bool,
}

/// The project's walk: hidden files left out, `.gitignore` (in a repository or not), `.ignore` and git's excludes
/// applied unless `include_ignored`. The one definition of « the project's files » (the search; the file index too).
pub fn walk_builder(root: &Path, include_ignored: bool) -> WalkBuilder {
    let mut b = WalkBuilder::new(root);
    b.hidden(true).parents(true).require_git(false).follow_links(false);
    if include_ignored {
        b.ignore(false).git_ignore(false).git_global(false).git_exclude(false);
    }
    b
}

/// Searches `root` for `q`. `overlay`: the text of an open, modified document, searched instead of its file. Each file
/// with matches goes to `out` as soon as it is read (in no particular order). Stops early when `cancel` is cancelled
/// (what was found is still counted) or at `q.max_matches`.
pub fn search(
    root: &Path,
    q: &Query,
    overlay: &(dyn Fn(&Path) -> Option<String> + Sync),
    cancel: CancellationToken,
    out: impl FnMut(FileMatches) + Send,
) -> Result<Summary, QueryError> {
    let (pattern, matcher, builder) = prepare(root, q)?;
    let shared = Shared { pattern, matcher, cancel, max: q.max_matches, reserved: AtomicUsize::new(0), truncated: AtomicBool::new(false) };
    let out = Mutex::new((out, Summary::default()));
    builder.build_parallel().run(|| {
        let mut searcher = SearcherBuilder::new().binary_detection(BinaryDetection::quit(b'\0')).line_number(true).build();
        let (shared, out) = (&shared, &out);
        Box::new(move |entry| {
            if shared.stopped() {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else { return WalkState::Continue };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path();
            let mut sink = Collect { shared, lines: Vec::new(), count: 0, over: false, binary: false };
            let doc = overlay(path);
            let read = match &doc {
                Some(text) => searcher.search_slice(&shared.matcher, text.as_bytes(), &mut sink),
                None => searcher.search_path(&shared.matcher, path, &mut sink),
            };
            // An unreadable file is skipped, as ripgrep does; a binary one even if it matched before its NUL byte.
            if read.is_err() || sink.binary {
                return WalkState::Continue;
            }
            if sink.lines.is_empty() {
                // No room left before its first match.
                if sink.over {
                    shared.truncated.store(true, Ordering::Relaxed);
                }
                return WalkState::Continue;
            }
            let (mut lines, mut over) = (sink.lines, sink.over);
            // grep numbers lines by `\n` only. shortcut: a matching file is read a second time to look for other breaks
            // (from the system's cache); fold it into the first read if Task 13 measures a cost.
            if let Some(text) = doc.or_else(|| read_text(path))
                && query::has_other_breaks(&text)
            {
                lines = renumber(&shared.pattern, &text);
                over = false; // the whole text was searched; the cap is applied below
            }
            let n = count(&lines);
            let room = shared.max.saturating_sub(shared.reserved.fetch_add(n, Ordering::Relaxed));
            if n > room {
                keep(&mut lines, room);
                over = true;
            }
            if over {
                shared.truncated.store(true, Ordering::Relaxed);
            }
            if !lines.is_empty() {
                let mut out = out.lock().unwrap();
                out.1.files += 1;
                out.1.matches += count(&lines);
                (out.0)(FileMatches { path: path.display().to_string(), matches: lines });
            }
            WalkState::Continue
        })
    });
    let mut summary = out.into_inner().unwrap().1;
    summary.truncated = shared.truncated.load(Ordering::Relaxed);
    Ok(summary)
}

/// Whether `q` can run (pattern and globs), without searching: the error the panel shows.
pub fn check(root: &Path, q: &Query) -> Result<(), QueryError> {
    prepare(root, q).map(|_| ())
}

fn prepare(root: &Path, q: &Query) -> Result<(Pattern, RegexMatcher, WalkBuilder), QueryError> {
    let pattern = Pattern::new(q)?;
    let matcher = Pattern::line_matcher(q)?;
    let mut builder = walk_builder(root, q.include_ignored);
    let globs: Vec<String> = q.include.iter().map(|g| g.trim().to_string()).chain(q.exclude.iter().map(|g| format!("!{}", g.trim()))).collect();
    let globs: Vec<&String> = globs.iter().filter(|g| !g.is_empty() && *g != "!").collect();
    if !globs.is_empty() {
        let mut o = OverrideBuilder::new(root);
        for g in globs {
            o.add(g).map_err(|e| QueryError::Glob(e.to_string()))?;
        }
        builder.overrides(o.build().map_err(|e| QueryError::Glob(e.to_string()))?);
    }
    Ok((pattern, matcher, builder))
}

struct Shared {
    pattern: Pattern,
    matcher: RegexMatcher,
    cancel: CancellationToken,
    max: usize,
    /// Matches taken by every thread so far (the cap is shared).
    reserved: AtomicUsize,
    truncated: AtomicBool,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.cancel.is_cancelled() || self.truncated.load(Ordering::Relaxed)
    }
}

/// The text shown for a line (cut at `MAX_LINE_CHARS`).
fn shown(text: &str) -> String {
    if text.chars().count() > MAX_LINE_CHARS { text.chars().take(MAX_LINE_CHARS).collect() } else { text.to_string() }
}

fn ranges(pattern: &Pattern, line: &str) -> Vec<(u32, u32)> {
    pattern.find(line).iter().map(|f| (f.start, f.end)).collect()
}

fn count(lines: &[LineMatch]) -> usize {
    lines.iter().map(|l| l.ranges.len()).sum()
}

/// Keeps the first `room` matches of `lines`.
fn keep(lines: &mut Vec<LineMatch>, mut room: usize) {
    lines.retain_mut(|l| {
        l.ranges.truncate(room);
        room -= l.ranges.len();
        !l.ranges.is_empty()
    });
}

/// The matches of a file whose text has line breaks grep does not see (a lone `\r`, a form feed…): found again line by
/// line as the core's documents number them, so that a replacement lands where the search showed it.
fn renumber(pattern: &Pattern, text: &str) -> Vec<LineMatch> {
    query::split_lines(text)
        .into_iter()
        .enumerate()
        .filter_map(|(n, line)| {
            let ranges = ranges(pattern, line);
            (!ranges.is_empty()).then(|| LineMatch { line: n as u32, text: shown(line), ranges })
        })
        .collect()
}

/// A file's text as the core would open it (UTF-8, BOM dropped); `None`: not UTF-8 (the core cannot edit it).
fn read_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    String::from_utf8(body.to_vec()).ok()
}

/// One file's lines with matches. The cap is taken once the file is known not to be binary (its matches are then
/// reserved); meanwhile `matched` only stops early when the matches already reserved leave no room.
struct Collect<'a> {
    shared: &'a Shared,
    lines: Vec<LineMatch>,
    count: usize,
    /// Stopped at the cap: the file may have more matches.
    over: bool,
    binary: bool,
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, m: &SinkMatch<'_>) -> Result<bool, std::io::Error> {
        if self.shared.stopped() {
            return Ok(false);
        }
        // At the cap, the rest of the file is still read: a NUL byte further on makes it binary (and its matches void).
        if self.over {
            return Ok(true);
        }
        let bytes = m.bytes();
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let text = String::from_utf8_lossy(bytes);
        let mut ranges = ranges(&self.shared.pattern, &text);
        // A line grep found but no match survives (whole word): not a match.
        if ranges.is_empty() {
            return Ok(true);
        }
        let room = self.shared.max.saturating_sub(self.shared.reserved.load(Ordering::Relaxed) + self.count);
        if ranges.len() > room {
            ranges.truncate(room);
            self.over = true;
        }
        if !ranges.is_empty() {
            self.count += ranges.len();
            let line = m.line_number().unwrap_or(1).saturating_sub(1) as u32;
            self.lines.push(LineMatch { line, text: shown(&text), ranges });
        }
        Ok(!self.shared.stopped())
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> Result<bool, std::io::Error> {
        self.binary = true;
        Ok(false)
    }

    fn finish(&mut self, _: &Searcher, f: &SinkFinish) -> Result<(), std::io::Error> {
        self.binary |= f.binary_byte_offset().is_some();
        Ok(())
    }
}
