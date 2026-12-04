use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use absinthe_search::{plan_replace, search, FileMatches, Query, ReplaceError, Summary, TextEdit};
use tokio_util::sync::CancellationToken;

fn write(root: &Path, rel: &str, content: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn query(pattern: &str) -> Query {
    Query { pattern: pattern.into(), ..Query::default() }
}

/// The files found (relative, `/`-separated, sorted) and the summary.
fn run_with(root: &Path, q: &Query, overlay: &(dyn Fn(&Path) -> Option<String> + Sync)) -> (Vec<FileMatches>, Summary) {
    let found = Mutex::new(Vec::new());
    let summary = search(root, q, overlay, CancellationToken::new(), |f| found.lock().unwrap().push(f)).unwrap();
    let mut found = found.into_inner().unwrap();
    for f in &mut found {
        f.path = Path::new(&f.path).strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    (found, summary)
}

fn run(root: &Path, q: &Query) -> (Vec<FileMatches>, Summary) {
    run_with(root, q, &|_| None)
}

fn paths(found: &[FileMatches]) -> Vec<&str> {
    found.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn respects_gitignore() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, ".gitignore", b"target/\n*.log\n");
    write(root, "src/a.rs", b"fn needle() {}\n");
    write(root, "ui/b.ts", b"const needle = 1;\n");
    write(root, "target/debug/c.rs", b"needle\n");
    write(root, "x.log", b"needle\n");
    write(root, ".hidden/d.rs", b"needle\n");
    let (found, summary) = run(root, &query("needle"));
    assert_eq!(paths(&found), ["src/a.rs", "ui/b.ts"], "ignored and hidden files are left out");
    assert_eq!((summary.files, summary.matches, summary.truncated), (2, 2, false));
    // « Fichiers ignorés »: ignored files too, hidden ones still not (`.git`).
    let (found, _) = run(root, &Query { include_ignored: true, ..query("needle") });
    assert_eq!(paths(&found), ["src/a.rs", "target/debug/c.rs", "ui/b.ts", "x.log"]);
    // Include / exclude globs (gitignore syntax, relative to the root).
    let (found, _) = run(root, &Query { include: vec!["*.rs".into()], ..query("needle") });
    assert_eq!(paths(&found), ["src/a.rs"]);
    let (found, _) = run(root, &Query { exclude: vec!["src/".into()], ..query("needle") });
    assert_eq!(paths(&found), ["ui/b.ts"]);
    assert!(search(root, &Query { include: vec!["a{".into()], ..query("needle") }, &|_| None, CancellationToken::new(), |_| {}).is_err(), "bad glob");
}

#[test]
fn skips_binary_and_cancels() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "image.bin", b"needle\0\x01\x02needle");
    write(root, "text.txt", b"needle\n");
    let (found, _) = run(root, &query("needle"));
    assert_eq!(paths(&found), ["text.txt"], "a file with a NUL byte is binary: skipped");

    for i in 0..5000 {
        write(root, &format!("many/{}/{i}.txt", i % 50), b"one needle\nanother needle\n");
    }
    let cancel = CancellationToken::new();
    let cancelled_at = Mutex::new(None);
    let mut seen = 0;
    let summary = search(root, &query("needle"), &|_| None, cancel.clone(), |_| {
        seen += 1;
        if seen == 1 {
            cancel.cancel();
            *cancelled_at.lock().unwrap() = Some(Instant::now());
        }
    })
    .unwrap();
    let stopped_in = cancelled_at.lock().unwrap().unwrap().elapsed();
    // The budget is 100 ms (measured in the app, Task 13); a generous bound here so a loaded machine does not flake.
    assert!(stopped_in < Duration::from_secs(2), "stopped {stopped_in:?} after the cancel");
    assert!(summary.files < 5000, "cancelled before the end ({} files)", summary.files);

    // The cap: at most `max_matches`, then `truncated`.
    let (found, summary) = run(root, &Query { max_matches: 10, ..query("needle") });
    assert!(summary.truncated);
    assert_eq!(summary.matches, 10);
    assert_eq!(found.iter().map(|f| f.matches.iter().map(|m| m.ranges.len()).sum::<usize>()).sum::<usize>(), 10);
}

#[test]
fn open_document_text_wins_over_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "a.rs", b"old text\n");
    write(root, "b.rs", b"needle on disk\n");
    write(root, "c.rs", b"needle\n");
    let a = root.join("a.rs");
    let b = root.join("b.rs");
    let overlay = |p: &Path| {
        if p == a {
            Some("typed\r\nnew needle\n".to_string())
        } else if p == b {
            Some("removed in the editor\n".to_string())
        } else {
            None
        }
    };
    let (found, _) = run_with(root, &query("needle"), &overlay);
    assert_eq!(paths(&found), ["a.rs", "c.rs"]);
    let m = &found[0].matches[0];
    assert_eq!((m.line, m.text.as_str(), m.ranges.as_slice()), (1, "new needle", &[(4, 10)][..]), "0-based line, no line end");
}

#[test]
fn whole_word_and_case() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "a.txt", b"Foo foo foobar FOO my_foo\n");
    let ranges = |q: Query| run(root, &q).0.first().map(|f| f.matches[0].ranges.clone()).unwrap_or_default();
    assert_eq!(ranges(query("foo")), [(0, 3), (4, 7), (8, 11), (15, 18), (22, 25)], "case-insensitive by default");
    assert_eq!(ranges(Query { case_sensitive: true, ..query("foo") }), [(4, 7), (8, 11), (22, 25)]);
    assert_eq!(ranges(Query { whole_word: true, ..query("foo") }), [(0, 3), (4, 7), (15, 18)]);
    assert_eq!(ranges(Query { whole_word: true, case_sensitive: true, ..query("foo") }), [(4, 7)]);
    // Literal by default: « . » is a dot.
    assert_eq!(ranges(query("o.f")), Vec::<(u32, u32)>::new());
    assert_eq!(ranges(Query { regex: true, ..query("o.f") }), [(2, 5), (6, 9)]);
    let bad = search(root, &Query { regex: true, ..query("foo(") }, &|_| None, CancellationToken::new(), |_| {});
    assert!(bad.unwrap_err().to_string().contains("Expression régulière invalide"));
    // A match refused as a whole word does not hide the one that starts inside it.
    write(root, "a.txt", b"ba a a\n");
    assert_eq!(ranges(Query { whole_word: true, ..query("a a") }), [(3, 6)]);
}

#[test]
fn lines_are_numbered_as_the_core_numbers_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // A form feed and a lone CR are line breaks for the core's documents (ropey), not for grep.
    write(root, "ff.c", b"a\x0cb needle\nc\rneedle d\r\nneedle\n");
    let (found, summary) = run(root, &query("needle"));
    let lines: Vec<_> = found[0].matches.iter().map(|m| (m.line, m.text.as_str(), m.ranges.clone())).collect();
    assert_eq!(lines, [(1, "b needle", vec![(2, 8)]), (3, "needle d", vec![(0, 6)]), (4, "needle", vec![(0, 6)])]);
    assert_eq!(summary.matches, 3);
    // The replacement plans on the same lines.
    let text = "a\x0cb needle\nc\rneedle d\r\nneedle\n";
    let edits = plan_replace(text, &query("needle"), &[(1, 2), (3, 0), (4, 0)], "pin").unwrap();
    assert_eq!(edits.iter().map(|e| (e.line, e.start, e.end)).collect::<Vec<_>>(), [(1, 2, 8), (3, 0, 6), (4, 0, 6)]);
}

#[test]
fn binary_file_found_late_leaves_the_cap_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // Five matches, then a NUL byte past grep's first 64 KiB buffer: binary, found only after its matches.
    let mut bin = b"needle\n".repeat(5);
    bin.extend(std::iter::repeat_n(b'x', 100_000));
    bin.push(0);
    write(root, "late.bin", &bin);
    for i in 0..3 {
        write(root, &format!("t{i}.txt"), b"needle\n");
    }
    let (found, summary) = run(root, &Query { max_matches: 4, ..query("needle") });
    assert_eq!(paths(&found), ["t0.txt", "t1.txt", "t2.txt"]);
    assert_eq!((summary.matches, summary.truncated), (3, false));
}

#[test]
fn utf16_ranges_after_non_ascii() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // « é » is 1 UTF-16 unit (2 bytes), « 😀 » 2 units (4 bytes).
    write(root, "a.md", "é😀 needle et needle\n".as_bytes());
    let long = format!("{}needle\n", "x".repeat(3000));
    write(root, "long.txt", long.as_bytes());
    let (found, _) = run(root, &query("needle"));
    assert_eq!(found[0].matches[0].ranges, [(4, 10), (14, 20)]);
    let m = &found[1].matches[0];
    assert_eq!(m.text.chars().count(), 2000, "shown text cut at 2 000 characters");
    assert_eq!(m.ranges, [(3000, 3006)], "ranges stay those of the whole line");
}

#[test]
fn regex_capture_replace() {
    let text = "let a = foo(1);\r\nfoo(22) + foo(3)\n";
    let q = Query { regex: true, ..query(r"foo\((\d+)\)") };
    let edits = plan_replace(text, &q, &[(0, 8), (1, 0)], "bar(${1}0)").unwrap();
    assert_eq!(
        edits,
        [
            TextEdit { line: 0, start: 8, end: 14, new_text: "bar(10)".into() },
            TextEdit { line: 1, start: 0, end: 7, new_text: "bar(220)".into() },
        ],
        "only the selected matches; `$1` expanded"
    );
    // Literal mode: `$1` is text.
    let edits = plan_replace("a.b a.b", &query("a.b"), &[(0, 4)], "$1").unwrap();
    assert_eq!(edits, [TextEdit { line: 0, start: 4, end: 7, new_text: "$1".into() }]);
}

#[test]
fn replace_skips_changed_file() {
    let q = query("needle");
    assert!(plan_replace("a needle\n", &q, &[(0, 2)], "pin").is_ok());
    // The text changed since the search: the match is no longer where it was.
    assert_eq!(plan_replace("an needle\n", &q, &[(0, 2)], "pin"), Err(ReplaceError::Changed));
    assert_eq!(plan_replace("a needle\n", &q, &[(1, 0)], "pin"), Err(ReplaceError::Changed), "line gone");
    assert!(matches!(plan_replace("x", &Query { regex: true, ..query("(") }, &[(0, 0)], "y"), Err(ReplaceError::Query(_))));
}
