//! crates.io's sparse index (`https://index.crates.io/<prefix>/<name>`): one JSON line per release. Yanked releases
//! and prereleases are left out; a crate's releases are kept for the session (a reload after `cargo add` reuses them).

use absinthe_i18n::tr;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use semver::{Version, VersionReq};
use serde::Deserialize;
use tokio::sync::Semaphore;

/// The index's file of `name` (`se/rd/serde`, `3/s/syn`, `2/cc`, `1/a`), lowercase.
pub fn index_path(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    match n.len() {
        1 => format!("1/{n}"),
        2 => format!("2/{n}"),
        3 => format!("3/{}/{n}", &n[..1]),
        _ => format!("{}/{}/{n}", &n[..2], &n[2..4]),
    }
}

#[derive(Deserialize)]
struct Line {
    vers: String,
    #[serde(default)]
    yanked: bool,
}

/// The usable releases of an index file: neither yanked nor prereleases.
pub fn parse_index(text: &str) -> Vec<Version> {
    text.lines()
        .filter_map(|l| serde_json::from_str::<Line>(l).ok())
        .filter(|l| !l.yanked)
        .filter_map(|l| Version::parse(&l.vers).ok())
        .filter(|v| v.pre.is_empty())
        .collect()
}

/// The latest release, and the latest one `requirement` allows (`None` when it allows none, or cannot be read).
pub fn pick(versions: &[Version], requirement: &str) -> (Option<String>, Option<String>) {
    let latest = versions.iter().max();
    let compatible = VersionReq::parse(requirement).ok().and_then(|r| versions.iter().filter(|v| r.matches(v)).max());
    (latest.map(Version::to_string), compatible.map(Version::to_string))
}

/// The session's index client: a few requests at a time, each crate fetched once.
pub struct Crates {
    base: String,
    client: OnceLock<reqwest::Client>,
    cache: Mutex<HashMap<String, Vec<Version>>>,
    limit: Semaphore,
}

impl Default for Crates {
    fn default() -> Self {
        Crates::new("https://index.crates.io")
    }
}

impl Crates {
    pub fn new(base: &str) -> Crates {
        Crates { base: base.trim_end_matches('/').into(), client: OnceLock::new(), cache: Mutex::new(HashMap::new()), limit: Semaphore::new(8) }
    }

    pub fn cached(&self, name: &str) -> Option<Vec<Version>> {
        self.cache.lock().unwrap().get(name).cloned()
    }

    /// Keeps `name`'s releases for the session.
    pub fn remember(&self, name: &str, versions: Vec<Version>) {
        self.cache.lock().unwrap().insert(name.to_string(), versions);
    }

    /// `name`'s usable releases (none: not on crates.io).
    pub async fn versions(&self, name: &str) -> Result<Vec<Version>, String> {
        if let Some(v) = self.cached(name) {
            return Ok(v);
        }
        let client = match self.client.get() {
            Some(c) => c,
            None => {
                let c = reqwest::Client::builder().user_agent("AbsintheIDE (dependency check)").timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
                self.client.get_or_init(|| c)
            }
        };
        let _turn = self.limit.acquire().await.map_err(|e| e.to_string())?;
        let url = format!("{}/{}", self.base, index_path(name));
        let resp = client.get(&url).send().await.map_err(|e| format!("crates.io injoignable : {e}"))?;
        let versions = match resp.status().as_u16() {
            200 => parse_index(&resp.text().await.map_err(|e| format!("crates.io : {e}"))?),
            404 | 410 | 451 => Vec::new(),
            s => return Err(tr!("rs.project.registry.crates_io_answered_for", s = s, name = name)),
        };
        self.remember(name, versions.clone());
        Ok(versions)
    }

    /// `(latest, latest_compatible)` of crate `name` for `requirement`; `None` when crates.io does not have it.
    pub async fn crates_latest(&self, name: &str, requirement: &str) -> Result<Option<(String, Option<String>)>, String> {
        let versions = self.versions(name).await?;
        Ok(match pick(&versions, requirement) {
            (Some(latest), compatible) => Some((latest, compatible)),
            (None, _) => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps::tests::fixture;

    #[test]
    fn crates_index_skips_yanked_and_prerelease() {
        assert_eq!(index_path("serde"), "se/rd/serde");
        assert_eq!(index_path("Syn"), "3/s/syn");
        assert_eq!(index_path("cc"), "2/cc");
        assert_eq!(index_path("a"), "1/a");

        // Real lines of crates.io's `se/rd/serde` (0.7.6, 1.0.31 and 1.0.95 are yanked; 0.8.0-rc1, 1.0.172-alpha.0
        // are prereleases).
        let versions = parse_index(&fixture("crates-index-serde.txt"));
        let names: Vec<String> = versions.iter().map(Version::to_string).collect();
        assert_eq!(names, ["0.7.5", "0.9.0", "1.0.0", "1.0.30", "1.0.94", "1.0.171", "1.0.228", "1.0.229"]);
        assert_eq!(pick(&versions, "^1.0.100"), (Some("1.0.229".into()), Some("1.0.229".into())));
        assert_eq!(pick(&versions, "^0.7"), (Some("1.0.229".into()), Some("0.7.5".into())), "0.7.6 is yanked");
        assert_eq!(pick(&versions, "=1.0.31"), (Some("1.0.229".into()), None), "the one allowed is yanked");
        assert_eq!(pick(&versions, ">=1.0.95, <1.0.172"), (Some("1.0.229".into()), Some("1.0.171".into())), "no prerelease");
        assert_eq!(pick(&versions, "not a requirement").1, None);
        assert_eq!(pick(&[], "^1"), (None, None));
    }

    /// Against a local server: the index file is fetched once, an unknown crate is none.
    #[tokio::test]
    async fn crates_latest_fetches_once() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = fixture("crates-index-serde.txt");
        let server = tokio::spawn(async move {
            let mut paths = Vec::new();
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0; 4096];
                let n = sock.read(&mut buf).await.unwrap();
                let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap().to_string();
                let (status, text) = if path == "/se/rd/serde" { ("200 OK", body.as_str()) } else { ("404 Not Found", "") };
                let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len());
                sock.write_all(reply.as_bytes()).await.unwrap();
                paths.push(path);
            }
            paths
        });
        let crates = Crates::new(&format!("http://{addr}/"));
        assert_eq!(crates.crates_latest("serde", "^1.0").await.unwrap(), Some(("1.0.229".into(), Some("1.0.229".into()))));
        assert_eq!(crates.crates_latest("serde", "^0.9").await.unwrap(), Some(("1.0.229".into(), Some("0.9.0".into()))), "from the cache");
        assert_eq!(crates.crates_latest("no-such-crate-xyz", "^1").await.unwrap(), None);
        assert_eq!(server.await.unwrap(), ["/se/rd/serde", "/no/-s/no-such-crate-xyz"]);
    }
}
