//! Project-level helpers: directory listing order and path confinement.

use std::cmp::Ordering;
use std::path::{Component, Path, PathBuf};

pub use crate::fs::DirEntry;

/// Case-insensitive natural order: "file2" before "file10".
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Folders first, then natural order.
pub fn sort_entries(v: &mut [DirEntry]) {
    v.sort_by(|x, y| y.is_dir.cmp(&x.is_dir).then_with(|| natural_cmp(&x.name, &y.name)));
}

/// Lexical normalization: resolves `.` and `..` without touching the disk.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// `p` (absolute) with `.` and `..` resolved, when it is `root` or inside it.
/// Lexical on purpose (phase 7 decision): a link inside the project that leads outside (a linked package, a workspace
/// member) is followed, as the explorer shows it; every window runs the IDE's own code.
pub fn confine(root: &Path, p: &Path) -> Option<PathBuf> {
    let p = normalize(p);
    (p.has_root() && p.starts_with(normalize(root))).then_some(p)
}

/// True when `p` (absolute) is `root` or inside it, after resolving `..`.
pub fn is_within(root: &Path, p: &Path) -> bool {
    confine(root, p).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, is_dir: bool) -> DirEntry {
        DirEntry { name: name.into(), is_dir, is_symlink: false }
    }

    #[test]
    fn sort_entries_dirs_first_natural_order() {
        let mut v = vec![e("file10.rs", false), e("b", true), e("File2.rs", false), e("A", true), e("file1.rs", false)];
        sort_entries(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["A", "b", "file1.rs", "File2.rs", "file10.rs"]);
    }

    #[test]
    fn is_within_rejects_parent_escape() {
        let root = Path::new("/home/me/proj");
        assert!(is_within(root, Path::new("/home/me/proj/src/a.rs")));
        assert!(is_within(root, Path::new("/home/me/proj")));
        assert!(!is_within(root, Path::new("/home/me/proj/../secret")));
        assert!(!is_within(root, Path::new("/home/me/project2/a.rs")));
        assert!(!is_within(root, Path::new("/etc/passwd")));
    }

    #[test]
    fn confine_returns_the_normalized_path() {
        let root = Path::new("/home/me/proj");
        assert_eq!(confine(root, Path::new("/home/me/proj/sub/..")).as_deref(), Some(root), "`sub/..` is the root itself");
        assert_eq!(confine(root, Path::new("/home/me/proj/./a/../b")).as_deref(), Some(Path::new("/home/me/proj/b")));
        assert_eq!(confine(root, Path::new("/home/me/proj/../x")), None);
    }

    #[test]
    fn is_within_rejects_relative_paths() {
        assert!(!is_within(Path::new("/home/me/proj"), Path::new("src/a.rs")));
    }
}
