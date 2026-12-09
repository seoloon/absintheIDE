//! The core's side of `locales/*.json` (the UI's side is `ui/src/lib/i18n.ts`). A new language: its file, and a line
//! in `LANGUAGES`. French until told otherwise (what the tests read).

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const LANGUAGES: [(&str, &str); 2] = [("fr", include_str!("../../../locales/fr.json")), ("en", include_str!("../../../locales/en.json"))];

static CATALOGS: LazyLock<Vec<HashMap<String, String>>> =
    LazyLock::new(|| LANGUAGES.iter().map(|(_, json)| serde_json::from_str(json).expect("locales/*.json")).collect());
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// The `language` setting: a language's id, anything else follows the system (English when it has no catalog).
pub fn set_language(setting: &str) {
    let find = |id: &str| LANGUAGES.iter().position(|(l, _)| *l == id);
    let system = || sys_locale::get_locale().and_then(|l| find(l.split(['-', '_']).next().unwrap_or_default()));
    let index = find(setting).or_else(system).or_else(|| find("en")).unwrap_or(0);
    CURRENT.store(index, Ordering::Relaxed);
}

/// The current language's id (`fr`, `en`): its number format.
pub fn language() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].0
}

/// The message of `key` in the current language (the key itself if unknown, which the tests forbid).
pub fn get(key: &'static str) -> &'static str {
    CATALOGS[CURRENT.load(Ordering::Relaxed)].get(key).map_or(key, String::as_str)
}

/// `Intl.PluralRules`' « one » for `count` in the current language (French: 0 and 1; English: 1), as `trn` picks
/// `<key>_one` or `<key>_other`.
pub fn is_one(count: u64) -> bool {
    match LANGUAGES[CURRENT.load(Ordering::Relaxed)].0 {
        "fr" => count <= 1,
        _ => count == 1,
    }
}

/// `trn("key", count)`: `trn!("key_one", "key_other", count)` (both keys literal, for the key check).
#[macro_export]
macro_rules! trn {
    ($one:literal, $other:literal, $count:expr) => {{
        let n = $count;
        if $crate::is_one(n as u64) { $crate::tr!($one, count = n) } else { $crate::tr!($other, count = n) }
    }};
}

/// `{name}` replaced by its value, in one pass (a value holding braces is not read again).
pub fn fill(message: &str, args: &[(&str, String)]) -> String {
    let (mut out, mut rest) = (String::new(), message);
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let named = rest.find('}').and_then(|close| args.iter().find(|(n, _)| *n == &rest[1..close]).map(|a| (close, a)));
        match named {
            Some((close, (_, value))) => {
                out.push_str(value);
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `tr!("key")` is a `&'static str`; `tr!("key", name = value, …)` a `String`.
#[macro_export]
macro_rules! tr {
    ($key:literal) => {
        $crate::get($key)
    };
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::fill($crate::get($key), &[$((stringify!($name), $value.to_string())),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn holes(s: &str) -> BTreeSet<&str> {
        s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n)).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect()
    }

    #[test]
    fn every_language_has_every_message_with_the_same_holes() {
        let (fr, others) = CATALOGS.split_first().unwrap();
        for (i, other) in others.iter().enumerate() {
            let id = LANGUAGES[i + 1].0;
            assert_eq!(fr.keys().collect::<BTreeSet<_>>(), other.keys().collect::<BTreeSet<_>>(), "keys of {id}");
            for (key, message) in fr {
                assert_eq!(holes(message), holes(&other[key]), "{id}: {key}");
            }
        }
    }

    #[test]
    fn every_key_of_the_rust_code_exists() {
        fn walk(dir: &Path, missing: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if entry.file_name() != "target" && entry.file_name() != "i18n" {
                        walk(&path, missing);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let code = std::fs::read_to_string(&path).unwrap();
                    for (at, call) in code.match_indices("tr!(") {
                        // not the end of `include_str!`
                        let alone = !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
                        let part = &code[at + call.len()..];
                        if alone
                            && let Some((key, _)) = part.trim_start().strip_prefix('"').and_then(|p| p.split_once('"'))
                            && !CATALOGS[0].contains_key(key)
                        {
                            missing.push(format!("{}: {key}", path.display()));
                        }
                    }
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut missing = Vec::new();
        walk(&root.join("crates"), &mut missing);
        walk(&root.join("src-tauri/src"), &mut missing);
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn fill_reads_each_hole_once() {
        assert_eq!(fill("{a} et {b} {x}", &[("a", "{b}".into()), ("b", "2".into())]), "{b} et 2 {x}");
    }
}
