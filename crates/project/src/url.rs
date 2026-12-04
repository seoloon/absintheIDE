//! The local address a dev server prints when it is ready (Vite, Next.js, Tauri's `devUrl`), found in a task's
//! terminal output: the status bar shows its port, a click opens it.

/// Terminal output without its escape sequences (colours, cursor moves, titles): Vite colours the port apart from
/// the rest of its address.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in @..~.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            // OSC (a title, a link): up to BEL or ESC \.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The hosts a browser opens as they are printed (`0.0.0.0` is a listening address, printed beside `localhost`).
const HOSTS: [&str; 2] = ["localhost", "127.0.0.1"];

/// The first `http(s)://<local host>:<port>[/path]` of `text` (escape sequences ignored), as printed.
pub fn find_local_url(text: &str) -> Option<String> {
    let text = strip_ansi(text);
    let mut rest = text.as_str();
    while let Some(i) = rest.find("http") {
        let candidate = &rest[i..];
        rest = &rest[i + 4..];
        let Some(after) = candidate.strip_prefix("http://").or_else(|| candidate.strip_prefix("https://")) else { continue };
        let Some(host) = HOSTS.iter().find(|h| after.starts_with(*h)) else { continue };
        let Some(port) = after[host.len()..].strip_prefix(':') else { continue };
        let digits = port.chars().take_while(char::is_ascii_digit).count();
        // The port ends the authority: `http://localhost:80@evil.com/` is another host.
        let after_port = port[digits..].chars().next();
        if digits == 0 || after_port.is_some_and(|c| !(c == '/' || c.is_whitespace() || c.is_control() || "\"'<>`.,);".contains(c))) {
            continue;
        }
        let end = candidate.find(|c: char| c.is_whitespace() || c.is_control() || "\"'<>`".contains(c)).unwrap_or(candidate.len());
        return Some(candidate[..end].trim_end_matches(['.', ',', ')', ';']).to_string());
    }
    None
}

/// `:1420` of `http://localhost:1420/`.
pub fn port(url: &str) -> Option<u16> {
    let after = url.split_once("://")?.1;
    let host_port = after.split('/').next()?;
    host_port.rsplit_once(':')?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_vite_and_next_urls_through_ansi() {
        // Vite 6, as printed: the port in bold, the whole address in cyan.
        let vite = "\x1b[32m\x1b[1mVITE\x1b[22m v6.3.5\x1b[39m  ready in \x1b[1m312\x1b[22m ms\r\n\r\n  \x1b[32m➜\x1b[39m  \x1b[1mLocal\x1b[22m:   \x1b[36mhttp://localhost:\x1b[1m1420\x1b[22m/\x1b[39m\r\n";
        assert_eq!(find_local_url(vite).as_deref(), Some("http://localhost:1420/"));
        let next = "   ▲ Next.js 15.3.2\r\n   - Local:        http://localhost:3000\r\n   - Network:      http://192.168.1.12:3000\r\n";
        assert_eq!(find_local_url(next).as_deref(), Some("http://localhost:3000"));
        assert_eq!(find_local_url("Listening on http://127.0.0.1:8000/api (Ctrl+C)").as_deref(), Some("http://127.0.0.1:8000/api"));
        // A title (OSC) before it, and a remote or port-less address: not local ones.
        assert_eq!(find_local_url("\x1b]0;pnpm dev\x07see https://vitejs.dev or http://localhost/ then http://example.com:80"), None);
        assert_eq!(find_local_url("see http://localhost:80@evil.com/ or http://localhost:8080x"), None, "not a local address");
        assert_eq!(find_local_url("(http://localhost:4321)."), Some("http://localhost:4321".into()));
        assert_eq!(port("http://localhost:1420/"), Some(1420));
        assert_eq!(port("http://localhost:3000"), Some(3000));
    }
}
