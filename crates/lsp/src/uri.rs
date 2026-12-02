//! File paths ↔ `file://` URIs. Servers do not agree on the spelling of Windows URIs (VS Code-style
//! servers write `file:///d%3A/x`, rust-analyzer `file:///D:/x`): every URI from a server is normalized
//! before it is compared with the core's.

use std::path::{Path, PathBuf};

use url::Url;

/// `file:///D:/dir/a%20b.rs`. The drive letter is upper-cased so a path always has one spelling.
pub fn path_to_uri(p: &Path) -> String {
    let mut s = Url::from_file_path(p).map(String::from).unwrap_or_else(|_| format!("file://{}", p.display()));
    // `file:///d:/…` → `file:///D:/…`
    if s.len() > 9 && s.as_bytes()[9] == b':' {
        s[8..9].make_ascii_uppercase();
    }
    s
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    Url::parse(uri).ok()?.to_file_path().ok()
}

/// The core's spelling of a `file:` URI; other URIs are returned unchanged.
pub fn normalize_uri(uri: &str) -> String {
    uri_to_path(uri).map(|p| path_to_uri(&p)).unwrap_or_else(|| uri.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_roundtrip_with_spaces_and_unicode() {
        let p = if cfg!(windows) { PathBuf::from(r"D:\dev\mon projet\été.rs") } else { PathBuf::from("/dev/mon projet/été.rs") };
        let uri = path_to_uri(&p);
        assert!(uri.starts_with("file:///") && uri.contains("mon%20projet"), "{uri}");
        assert_eq!(uri_to_path(&uri).unwrap(), p);
    }

    #[cfg(windows)]
    #[test]
    fn lowercase_drive_and_encoded_colon_are_normalized() {
        assert_eq!(path_to_uri(Path::new(r"d:\x\a.rs")), "file:///D:/x/a.rs");
        assert_eq!(normalize_uri("file:///d%3A/x/a.rs"), "file:///D:/x/a.rs");
        assert_eq!(normalize_uri("file:///D:/x/a.rs"), "file:///D:/x/a.rs");
    }

    #[test]
    fn non_file_uri_is_kept() {
        assert_eq!(normalize_uri("untitled:Untitled-1"), "untitled:Untitled-1");
        assert_eq!(uri_to_path("https://example.com/a"), None);
    }
}
