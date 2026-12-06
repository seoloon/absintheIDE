//! `known_hosts`: the host key check. A host not listed is `Unknown` (the user decides, nothing is written before
//! that); a listed host with another key is `Changed` (always refused, whatever the user's answer); a `@revoked` key
//! is refused. Hashed names (`|1|salt|hash`) and `[host]:port` are read.
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// The host is listed with this key.
    Known,
    /// Not listed: the fingerprint to show (`SHA256:…`) and the key's type (`ssh-ed25519`).
    Unknown { fingerprint: String, key_type: String },
    /// Listed with another key: the fingerprints of the keys on file.
    Changed { expected: Vec<String> },
    Revoked,
}

/// `SHA256:` + the base64 (no padding) of the SHA-256 of the key's wire blob, as `ssh-keygen -l` prints it.
pub fn fingerprint(blob: &[u8]) -> String {
    format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(blob)))
}

/// How `known_hosts` names a host: `host`, or `[host]:port` off the default port.
pub fn entry_name(host: &str, port: u16) -> String {
    if port == 22 { host.to_string() } else { format!("[{host}]:{port}") }
}

fn wildcard(pattern: &str, text: &str) -> bool {
    fn go(p: &[u8], t: &[u8]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some((b'*', rest)) => (0..=t.len()).any(|i| go(rest, &t[i..])),
            Some((b'?', rest)) => !t.is_empty() && go(rest, &t[1..]),
            Some((c, rest)) => t.first().is_some_and(|x| x.eq_ignore_ascii_case(c)) && go(rest, &t[1..]),
        }
    }
    go(pattern.as_bytes(), text.as_bytes())
}

/// Whether the host field of a line names `name`.
fn names(field: &str, name: &str) -> bool {
    if let Some(hashed) = field.strip_prefix("|1|") {
        let Some((salt, hash)) = hashed.split_once('|') else { return false };
        let (Ok(salt), Ok(hash)) = (STANDARD.decode(salt), STANDARD.decode(hash)) else { return false };
        let Ok(mut mac) = Hmac::<sha1::Sha1>::new_from_slice(&salt) else { return false };
        mac.update(name.as_bytes());
        return mac.verify_slice(&hash).is_ok();
    }
    let mut hit = false;
    for p in field.split(',') {
        if let Some(neg) = p.strip_prefix('!') {
            if wildcard(neg, name) {
                return false;
            }
        } else if wildcard(p, name) {
            hit = true;
        }
    }
    hit
}

/// The check of `key` for `host:port` against `files` (a missing file is an empty one).
pub fn check(files: &[impl AsRef<Path>], host: &str, port: u16, key_type: &str, blob: &[u8]) -> Known {
    let name = entry_name(host, port);
    let mut on_file: Vec<String> = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            let first = parts.next().unwrap_or("");
            let (marker, hosts) = if first.starts_with('@') { (Some(first), parts.next().unwrap_or("")) } else { (None, first) };
            let (Some(kt), Some(b64)) = (parts.next(), parts.next()) else { continue };
            if marker == Some("@cert-authority") || !names(hosts, &name) {
                continue;
            }
            let Ok(listed) = STANDARD.decode(b64) else { continue };
            if marker == Some("@revoked") {
                if listed == blob {
                    return Known::Revoked;
                }
                continue;
            }
            if kt == key_type && listed == blob {
                // A `@revoked` line for the same key later in the files still wins: keep reading.
                on_file.clear();
                on_file.push(String::new());
                continue;
            }
            on_file.push(fingerprint(&listed));
        }
    }
    match on_file.as_slice() {
        [] => Known::Unknown { fingerprint: fingerprint(blob), key_type: key_type.to_string() },
        [only] if only.is_empty() => Known::Known,
        // Listed, with this key among them or not: a key of the same type that differs is a change.
        list if list.iter().any(String::is_empty) => Known::Known,
        list => Known::Changed { expected: list.to_vec() },
    }
}

/// Adds `host:port` with this key to `file`, after the user confirmed: nothing calls this before.
pub fn append(file: &Path, host: &str, port: u16, key_type: &str, blob: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let needs_newline = std::fs::read(file).is_ok_and(|b| !b.is_empty() && !b.ends_with(b"\n"));
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    if needs_newline {
        f.write_all(b"\n")?;
    }
    writeln!(f, "{} {} {}", entry_name(host, port), key_type, STANDARD.encode(blob))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"key-one-blob";
    const OTHER: &[u8] = b"key-two-blob";

    fn file(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("known_hosts");
        std::fs::write(&p, text).unwrap();
        (d, p)
    }

    fn hashed(name: &str) -> String {
        let salt = b"0123456789abcdefghij";
        let mut mac = Hmac::<sha1::Sha1>::new_from_slice(salt).unwrap();
        mac.update(name.as_bytes());
        format!("|1|{}|{}", STANDARD.encode(salt), STANDARD.encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn hashed_and_bracketed_entries() {
        let b64 = STANDARD.encode(KEY);
        let (_d, p) = file(&format!("{} ssh-ed25519 {b64}\n[ex.com]:2222 ssh-ed25519 {b64}\n*.lan,!bad.lan ssh-ed25519 {b64}\n", hashed("vps.example.com")));
        let files = [&p];
        assert_eq!(check(&files, "vps.example.com", 22, "ssh-ed25519", KEY), Known::Known, "hashed name");
        assert_eq!(check(&files, "ex.com", 2222, "ssh-ed25519", KEY), Known::Known, "bracketed port");
        assert!(matches!(check(&files, "ex.com", 22, "ssh-ed25519", KEY), Known::Unknown { .. }), "other port is another entry");
        assert_eq!(check(&files, "box.lan", 22, "ssh-ed25519", KEY), Known::Known, "wildcard");
        assert!(matches!(check(&files, "bad.lan", 22, "ssh-ed25519", KEY), Known::Unknown { .. }), "negated");
        match check(&files, "vps.example.com", 22, "ssh-ed25519", OTHER) {
            Known::Changed { expected } => assert_eq!(expected, [fingerprint(KEY)]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn revoked_is_refused() {
        let (_d, p) = file(&format!("@revoked * ssh-ed25519 {}\nh ssh-ed25519 {}\n", STANDARD.encode(KEY), STANDARD.encode(KEY)));
        assert_eq!(check(&[&p], "h", 22, "ssh-ed25519", KEY), Known::Revoked);
        assert_eq!(check(&[&p], "h", 22, "ssh-ed25519", OTHER), Known::Changed { expected: vec![fingerprint(KEY)] });
    }

    #[test]
    fn append_only_when_asked_and_missing_files_are_empty() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/known_hosts");
        assert!(matches!(check(&[&p], "h", 22, "ssh-ed25519", KEY), Known::Unknown { .. }));
        assert!(!p.exists(), "checking writes nothing");
        append(&p, "h", 2200, "ssh-ed25519", KEY).unwrap();
        assert_eq!(check(&[&p], "h", 2200, "ssh-ed25519", KEY), Known::Known);
        assert!(fingerprint(KEY).starts_with("SHA256:"));
    }
}
