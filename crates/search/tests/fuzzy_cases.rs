//! The palette's TypeScript port (`ui/src/commands/fuzzy.ts`) must rank like `nucleo-matcher` (conception phase 3 §5):
//! both are checked against the same cases, `tests/fixtures/fuzzy-cases.json`.
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    query: String,
    candidates: Vec<String>,
    expected: Vec<String>,
    /// nucleo's scores, in that order: the port must find the same numbers.
    scores: Vec<u32>,
}

#[test]
fn nucleo_ranks_the_shared_cases() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/fuzzy-cases.json")).unwrap();
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    for c in cases {
        let pattern = Pattern::new(&c.query, CaseMatching::Smart, Normalization::Smart, AtomKind::Fuzzy);
        let mut scored: Vec<(u32, &String)> = c.candidates.iter().filter_map(|s| pattern.score(Utf32Str::new(s, &mut buf), &mut matcher).map(|n| (n, s))).collect();
        // Stable: equal scores keep the candidates' order (as the TypeScript port does).
        scored.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        let got: Vec<&String> = scored.iter().map(|(_, s)| *s).collect();
        assert_eq!(got, c.expected.iter().collect::<Vec<_>>(), "{} (scores {:?})", c.name, scored);
        assert_eq!(scored.iter().map(|(n, _)| *n).collect::<Vec<_>>(), c.scores, "{}", c.name);
    }
}
