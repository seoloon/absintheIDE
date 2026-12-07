//! Language servers speak `file://` URIs of the machine they run on: a remote project's `ssh://vps/srv/x/a.rs` becomes
//! `file:///srv/x/a.rs` for its server and back for the editor. Percent-encoding is applied byte by byte (UTF-8).
use absinthe_i18n::tr;
use absinthe_core::host::{HostId, ProjectUri, normalize};

fn encode(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(s: &str) -> Result<String, String> {
    let bytes = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3).ok_or(tr!("rs.remote.uri.incomplete_sequence"))?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| tr!("rs.remote.uri.unreadable_sequence"))?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "chemin non UTF-8".to_string())
}

/// The URI the remote language server knows the file by.
pub fn to_server(uri: &str) -> Result<String, String> {
    let u = ProjectUri::parse(uri)?;
    if !u.is_remote() {
        return Err(tr!("rs.remote.uri.is_not_a_remote_path", uri = uri));
    }
    Ok(format!("file://{}", encode(&u.path)))
}

/// The editor's address for a `file://` URI sent by the server of `host`.
pub fn from_server(host: &str, file_uri: &str) -> Result<String, String> {
    let path = file_uri.strip_prefix("file://").ok_or_else(|| tr!("rs.remote.uri.is_not_a_file_uri", file_uri = file_uri))?;
    let path = normalize(&decode(path)?)?;
    Ok(ProjectUri { host: HostId::Ssh(host.to_string()), path }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_translation_roundtrip() {
        for p in ["ssh://vps/srv/x/a.rs", "ssh://vps/srv/a b/100%/é.rs", "ssh://vps/srv/x/#frag?q"] {
            let server = to_server(p).unwrap();
            assert!(server.starts_with("file:///") && !server.contains(' ') && !server[8..].contains(['#', '?']), "{server}");
            assert_eq!(from_server("vps", &server).unwrap(), p);
        }
        assert_eq!(to_server("ssh://vps/srv/a b").unwrap(), "file:///srv/a%20b");
        assert!(to_server("/local/path").is_err() && from_server("vps", "http://x").is_err());
    }
}
