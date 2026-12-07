//! `~/.ssh/config` read the way OpenSSH reads it: `Host` blocks (wildcards, `!` negation), the first value obtained for
//! a keyword wins, `Include` with globs, `%h %u %r %p %%` and `~` expanded, `ProxyJump` chains. A directive this reader
//! does not know is reported (« Sortie › SSH »), never silently dropped.
use absinthe_i18n::tr;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct SshFiles {
    /// The user's file (`None`: no configuration, defaults only).
    pub user_config: Option<PathBuf>,
    pub home: PathBuf,
}

impl SshFiles {
    pub fn for_home(home: &Path) -> Self {
        Self { user_config: Some(home.join(".ssh").join("config")), home: home.to_path_buf() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Strict {
    /// Unknown host: ask the user; a changed key is always refused.
    #[default]
    Ask,
    /// Unknown host: refuse (`StrictHostKeyChecking yes`).
    Yes,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct HostConfig {
    /// What the user typed (the `Host` alias).
    pub alias: String,
    pub host_name: String,
    pub user: Option<String>,
    pub port: u16,
    pub identity_files: Vec<PathBuf>,
    pub identities_only: bool,
    pub identity_agent: Option<String>,
    pub proxy_jump: Vec<HostConfig>,
    pub proxy_command: Option<String>,
    pub server_alive_interval: Option<u32>,
    pub connect_timeout: Option<u32>,
    pub known_hosts_files: Vec<PathBuf>,
    pub strict: Strict,
}

/// A named host of the configuration (no wildcard), for the « Hôtes » panel and the completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEntry {
    pub name: String,
}

/// `(keyword lowercased, value)` of the lines that apply to `host`, in file order, `Include`s expanded in place.
fn directives(files: &SshFiles, host: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(p) = &files.user_config {
        read_file(p, files, host, &mut out, 0, &mut true);
    }
    out
}

fn read_file(path: &Path, files: &SshFiles, host: &str, out: &mut Vec<(String, String)>, depth: u8, applies: &mut bool) {
    if depth > 8 {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return };
    for line in text.lines() {
        let Some((key, value)) = split_directive(line) else { continue };
        match key.as_str() {
            "host" => *applies = host_matches(&value, host),
            // `Match` is not interpreted: its block is skipped and reported.
            "match" => {
                *applies = false;
                out.push(("match".into(), value));
            }
            "include" => {
                for pattern in tokens(&value) {
                    for file in glob_files(&expand_path(&pattern, files), &files.home) {
                        let mut inner = *applies;
                        read_file(&file, files, host, out, depth + 1, &mut inner);
                    }
                }
            }
            _ if *applies => out.push((key, value)),
            _ => {}
        }
    }
}

/// `Key value`, `Key=value`, `Key = value`; comments and blank lines are `None`.
fn split_directive(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let at = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = line[..at].to_ascii_lowercase();
    let value = line[at..].trim_start_matches(|c: char| c.is_whitespace() || c == '=').trim();
    (!value.is_empty()).then(|| (key, value.trim_matches('"').to_string()))
}

fn tokens(value: &str) -> Vec<String> {
    value.split_whitespace().map(|t| t.trim_matches('"').to_string()).collect()
}

/// A `Host` line's patterns against `host`: a match of one positive pattern and none of the `!` ones.
fn host_matches(patterns: &str, host: &str) -> bool {
    let mut matched = false;
    for p in tokens(patterns) {
        if let Some(neg) = p.strip_prefix('!') {
            if wildcard(neg, host) {
                return false;
            }
        } else if wildcard(&p, host) {
            matched = true;
        }
    }
    matched
}

/// `*` and `?` only, as in OpenSSH patterns; case-insensitive for host names.
fn wildcard(pattern: &str, text: &str) -> bool {
    fn go(p: &[char], t: &[char]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some(('*', rest)) => (0..=t.len()).any(|i| go(rest, &t[i..])),
            Some(('?', rest)) => !t.is_empty() && go(rest, &t[1..]),
            Some((c, rest)) => t.first().is_some_and(|x| x.eq_ignore_ascii_case(c)) && go(rest, &t[1..]),
        }
    }
    go(&pattern.chars().collect::<Vec<_>>(), &text.chars().collect::<Vec<_>>())
}

/// `~` and a relative `Include` (relative to `~/.ssh`).
fn expand_path(p: &str, files: &SshFiles) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        return files.home.join(rest);
    }
    let path = PathBuf::from(p);
    if path.is_absolute() { path } else { files.home.join(".ssh").join(p) }
}

/// The files `pattern` names: a literal file, or the entries of its folder matching the last component's wildcards.
fn glob_files(pattern: &Path, _home: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (pattern.parent(), pattern.file_name().and_then(|n| n.to_str())) else { return Vec::new() };
    if !name.contains(['*', '?']) {
        return vec![pattern.to_path_buf()];
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(|n| wildcard(name, n))).map(|e| e.path()).collect();
    found.sort();
    found
}

/// `%h` the real host, `%r` the remote user, `%u` the local user, `%p` the port, `%% `.
fn expand_tokens(s: &str, host: &str, user: &str, local_user: &str, port: u16) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(host),
            Some('r') => out.push_str(user),
            Some('u') => out.push_str(local_user),
            Some('p') => out.push_str(&port.to_string()),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    out
}

fn local_user() -> String {
    std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default()
}

/// The configuration for `alias` and the directives this reader does not interpret (`Match`, `ControlMaster`…).
pub fn resolve(alias: &str, files: &SshFiles) -> Result<(HostConfig, Vec<String>), String> {
    resolve_depth(alias, files, 0)
}

const HANDLED: [&str; 14] = [
    "hostname", "user", "port", "identityfile", "identitiesonly", "identityagent", "proxyjump", "proxycommand", "serveraliveinterval", "connecttimeout", "userknownhostsfile",
    "stricthostkeychecking", "host", "include",
];
/// Accepted without effect: they change nothing this client does.
const IGNORED: [&str; 8] = ["addkeystoagent", "forwardagent", "compression", "loglevel", "serveralivecountmax", "tcpkeepalive", "preferredauthentications", "sendenv"];

fn resolve_depth(alias: &str, files: &SshFiles, depth: u8) -> Result<(HostConfig, Vec<String>), String> {
    if depth > 8 {
        return Err(tr!("rs.remote.config.proxyjump_chain_too_long").into());
    }
    let list = directives(files, alias);
    // OpenSSH: the first value obtained for a keyword wins; list-like keywords accumulate.
    let first = |k: &str| list.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let unknown: Vec<String> = list.iter().filter(|(k, _)| !HANDLED.contains(&k.as_str()) && !IGNORED.contains(&k.as_str())).map(|(k, v)| format!("{k} {v}")).collect();
    let me = local_user();
    let (user_raw, port) = (first("user"), first("port").and_then(|p| p.parse::<u16>().ok()).unwrap_or(22));
    let host_name = first("hostname").map_or_else(|| alias.to_string(), |h| expand_tokens(&h, alias, user_raw.as_deref().unwrap_or(&me), &me, port));
    let user = user_raw.clone();
    let remote_user = user.clone().unwrap_or_else(|| me.clone());
    let identity_files = list
        .iter()
        .filter(|(k, _)| k == "identityfile")
        .map(|(_, v)| expand_path(&expand_tokens(v, &host_name, &remote_user, &me, port), files))
        .collect();
    let known_hosts_files = match first("userknownhostsfile") {
        Some(v) => tokens(&v).iter().filter(|t| t.as_str() != "none").map(|t| expand_path(t, files)).collect(),
        None => vec![files.home.join(".ssh").join("known_hosts"), files.home.join(".ssh").join("known_hosts2")],
    };
    let mut proxy_jump = Vec::new();
    if let Some(chain) = first("proxyjump").filter(|c| !c.eq_ignore_ascii_case("none")) {
        for hop in chain.split(',') {
            let hop = hop.trim();
            let (user_at, rest) = hop.split_once('@').map_or((None, hop), |(u, r)| (Some(u.to_string()), r));
            let (name, hop_port) = rest.rsplit_once(':').and_then(|(n, p)| p.parse::<u16>().ok().map(|p| (n, Some(p)))).unwrap_or((rest, None));
            let (mut cfg, _) = resolve_depth(name, files, depth + 1)?;
            cfg.user = user_at.or(cfg.user);
            if let Some(p) = hop_port {
                cfg.port = p;
            }
            proxy_jump.push(cfg);
        }
    }
    let cfg = HostConfig {
        alias: alias.to_string(),
        host_name,
        user,
        port,
        identity_files,
        identities_only: first("identitiesonly").is_some_and(|v| v.eq_ignore_ascii_case("yes")),
        identity_agent: first("identityagent").filter(|v| !v.eq_ignore_ascii_case("none")),
        proxy_jump,
        proxy_command: first("proxycommand").filter(|v| !v.eq_ignore_ascii_case("none")).map(|c| expand_tokens(&c, alias, &remote_user, &me, port)),
        server_alive_interval: first("serveraliveinterval").and_then(|v| v.parse().ok()),
        connect_timeout: first("connecttimeout").and_then(|v| v.parse().ok()),
        known_hosts_files,
        // `no` and `accept-new` are not honoured: an unknown host is asked about, a changed key is refused.
        strict: if first("stricthostkeychecking").is_some_and(|v| v.eq_ignore_ascii_case("yes")) { Strict::Yes } else { Strict::Ask },
    };
    Ok((cfg, unknown))
}

/// The hosts the configuration names (wildcards left out), in file order, `Include`s followed.
pub fn hosts(files: &SshFiles) -> Vec<HostEntry> {
    fn walk(path: &Path, files: &SshFiles, out: &mut Vec<HostEntry>, depth: u8) {
        if depth > 8 {
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else { return };
        for line in text.lines() {
            match split_directive(line) {
                Some((k, v)) if k == "host" => {
                    for name in tokens(&v).into_iter().filter(|n| !n.contains(['*', '?', '!'])) {
                        if !out.iter().any(|h| h.name == name) {
                            out.push(HostEntry { name });
                        }
                    }
                }
                Some((k, v)) if k == "include" => {
                    for p in tokens(&v) {
                        for f in glob_files(&expand_path(&p, files), &files.home) {
                            walk(&f, files, out, depth + 1);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    if let Some(p) = &files.user_config {
        walk(p, files, &mut out, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(config: &str, extra: &[(&str, &str)]) -> (tempfile::TempDir, SshFiles) {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".ssh/conf.d")).unwrap();
        std::fs::write(d.path().join(".ssh/config"), config).unwrap();
        for (name, text) in extra {
            std::fs::write(d.path().join(".ssh").join(name), text).unwrap();
        }
        let files = SshFiles::for_home(d.path());
        (d, files)
    }

    #[test]
    fn include_globs_and_wildcards() {
        let (_d, files) = home("Include conf.d/*.conf\nHost *\n  User fallback\n", &[("conf.d/a.conf", "Host vps\n  HostName 10.0.0.5\n  Port 2222\n"), ("conf.d/b.txt", "Host other\n  HostName nope\n")]);
        let (c, _) = resolve("vps", &files).unwrap();
        assert_eq!((c.host_name.as_str(), c.port, c.user.as_deref()), ("10.0.0.5", 2222, Some("fallback")));
        let names: Vec<_> = hosts(&files).into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["vps"], "wildcards and non-matching includes are not hosts");
    }

    #[test]
    fn first_match_wins_like_openssh() {
        let (_d, files) = home("Host vps\n  User deploy\n  IdentityFile ~/.ssh/a\nHost v*\n  User other\n  IdentityFile ~/.ssh/b\nHost !vps *\n  Port 99\n", &[]);
        let (c, _) = resolve("vps", &files).unwrap();
        assert_eq!(c.user.as_deref(), Some("deploy"), "the first value wins");
        assert_eq!(c.identity_files.len(), 2, "identity files accumulate");
        assert_eq!(c.port, 22, "`!vps` excludes the block");
        assert_eq!(resolve("zzz", &files).unwrap().0.port, 99);
    }

    #[test]
    fn tokens_expanded() {
        let (_d, files) = home("Host app\n  HostName %h.example.com\n  User u\n  IdentityFile ~/.ssh/id_%r_%h\n  ProxyCommand ssh -W %h:%p gw\n", &[]);
        let (c, _) = resolve("app", &files).unwrap();
        assert_eq!(c.host_name, "app.example.com");
        assert!(c.identity_files[0].ends_with(".ssh/id_u_app.example.com") || c.identity_files[0].to_string_lossy().ends_with("id_u_app.example.com"));
        assert_eq!(c.proxy_command.as_deref(), Some("ssh -W app:22 gw"));
    }

    #[test]
    fn proxy_jump_chain() {
        let (_d, files) = home("Host inner\n  HostName 10.1.1.1\n  ProxyJump bastion,me@edge:2200\nHost bastion\n  HostName b.example.com\n  User ops\nHost edge\n  HostName e.example.com\n", &[]);
        let (c, _) = resolve("inner", &files).unwrap();
        let hops: Vec<_> = c.proxy_jump.iter().map(|h| (h.host_name.as_str(), h.user.as_deref(), h.port)).collect();
        assert_eq!(hops, [("b.example.com", Some("ops"), 22), ("e.example.com", Some("me"), 2200)]);
    }

    #[test]
    fn unknown_directives_are_reported_and_match_is_skipped() {
        let (_d, files) = home("Host a\n  ControlMaster auto\n  Compression yes\nMatch host b\n  User nope\n", &[]);
        let (c, unknown) = resolve("a", &files).unwrap();
        assert!(unknown.iter().any(|u| u.starts_with("controlmaster")) && unknown.iter().any(|u| u.starts_with("match")));
        assert_eq!(c.user, None);
    }

    #[test]
    fn strict_yes_and_no_config() {
        let (_d, files) = home("Host s\n  StrictHostKeyChecking yes\nHost n\n  StrictHostKeyChecking no\n", &[]);
        assert_eq!(resolve("s", &files).unwrap().0.strict, Strict::Yes);
        assert_eq!(resolve("n", &files).unwrap().0.strict, Strict::Ask, "`no` is never honoured");
        let none = SshFiles { user_config: None, home: PathBuf::from("/h") };
        assert_eq!(resolve("x", &none).unwrap().0.host_name, "x");
    }
}
