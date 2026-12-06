//! A saved connection: everything but the secret. The password lives in the keychain under `secret` (a reference such
//! as `db/<id>`); this file never holds it, and `save` refuses anything that would carry one.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SslMode {
    Disable,
    #[default]
    Prefer,
    Require,
    VerifyFull,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    Postgres,
    Mysql,
    Mariadb,
    Sqlite,
    Redis,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    /// Keychain reference (`db/<id>`), never the password.
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub ssl: SslMode,
    #[serde(default)]
    pub ca: Option<PathBuf>,
    /// The SSH profile the connection goes through (Task 12).
    #[serde(default)]
    pub ssh: Option<String>,
    /// SQLite: the file.
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub redis_db: Option<u32>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub production: bool,
    #[serde(default)]
    pub color: Option<String>,
    /// A container the IDE created for this connection (its id): « DOCKER ».
    #[serde(default)]
    pub container: Option<String>,
    /// That container goes away when the project closes: « TEST ».
    #[serde(default)]
    pub temporary: bool,
    /// The project (a short fingerprint of its folder) a test database was created for.
    #[serde(default)]
    pub project: Option<String>,
}

impl Profile {
    pub fn new(id: &str, name: &str, engine: Engine) -> Self {
        Self { id: id.into(), name: name.into(), engine, host: None, port: None, database: None, user: None, secret: None, ssl: SslMode::default(), ca: None, ssh: None, path: None, redis_db: None, read_only: false, production: false, color: None, container: None, temporary: false, project: None }
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `postgres://u:p@host:5432/db?sslmode=require`, `mysql://…`, `redis://[:p@]host:6379/2`, `sqlite:path`: the profile, and
/// the password apart (it goes to the keychain; the address is kept nowhere).
pub fn parse_url(url: &str) -> Result<(Profile, Option<String>), String> {
    let url = url.trim();
    if let Some(path) = url.strip_prefix("sqlite:") {
        let path = path.trim_start_matches("//");
        let mut p = Profile::new("", Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("sqlite"), Engine::Sqlite);
        p.path = Some(path.into());
        return Ok((p, None));
    }
    let (scheme, rest) = url.split_once("://").ok_or("adresse sans schéma (postgres://, mysql://, redis://, sqlite:)")?;
    let engine = match scheme {
        "postgres" | "postgresql" => Engine::Postgres,
        "mysql" => Engine::Mysql,
        "mariadb" => Engine::Mariadb,
        "redis" | "rediss" => Engine::Redis,
        other => return Err(format!("schéma inconnu : {other}")),
    };
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (auth, location) = rest.rsplit_once('@').map_or(("", rest), |(a, l)| (a, l));
    let (user, password) = match auth.split_once(':') {
        Some((u, p)) => (u, Some(percent_decode(p))),
        None => (auth, None),
    };
    let (hostport, database) = location.split_once('/').unwrap_or((location, ""));
    let (host, port) = match hostport.rsplit_once(':').filter(|(h, _)| !h.ends_with(']')) {
        Some((h, p)) => (h, Some(p.parse::<u16>().map_err(|_| format!("port invalide : {p}"))?)),
        None => (hostport, None),
    };
    let mut p = Profile::new("", host, engine);
    p.host = Some(host.to_string()).filter(|h| !h.is_empty());
    p.port = port;
    p.user = Some(percent_decode(user)).filter(|u| !u.is_empty());
    if engine == Engine::Redis {
        p.redis_db = database.parse().ok();
    } else {
        p.database = Some(percent_decode(database)).filter(|d| !d.is_empty());
    }
    for kv in query.split('&') {
        if let Some(("sslmode" | "ssl-mode", v)) = kv.split_once('=') {
            p.ssl = match v {
                "disable" | "DISABLED" => SslMode::Disable,
                "require" | "REQUIRED" => SslMode::Require,
                "verify-full" | "verify-ca" | "VERIFY_IDENTITY" | "VERIFY_CA" => SslMode::VerifyFull,
                _ => SslMode::Prefer,
            };
        }
    }
    if scheme == "rediss" && p.ssl == SslMode::Prefer {
        p.ssl = SslMode::Require;
    }
    Ok((p, password.filter(|s| !s.is_empty())))
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    #[serde(default)]
    connection: Vec<Profile>,
}

pub fn load(path: &Path) -> Result<Vec<Profile>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str::<File>(&text).map(|f| f.connection).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

/// Writes the list; refuses a profile that would put a secret in the file (a `secret` that is not a keychain reference,
/// or credentials inside an address-like field).
pub fn save(path: &Path, profiles: &[Profile]) -> Result<(), String> {
    for p in profiles {
        let reference = p.secret.as_deref().is_none_or(|s| s.strip_prefix("db/").is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))));
        if !reference {
            return Err(format!("« {} » : le secret doit être une référence du trousseau (db/<id>), jamais une valeur", p.name));
        }
        for text in [&p.host, &p.database, &p.user].into_iter().flatten() {
            if text.contains("://") || text.contains('@') && text.contains(':') {
                return Err(format!("« {} » : un champ ressemble à une adresse avec identifiants", p.name));
            }
        }
    }
    let text = toml::to_string_pretty(&File { connection: profiles.to_vec() }).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_parsing_extracts_password() {
        let (p, pw) = parse_url("postgres://me:p%40ss%3Aword@db.example.com:5433/app?sslmode=require").unwrap();
        assert_eq!((p.engine, p.host.as_deref(), p.port, p.user.as_deref(), p.database.as_deref(), p.ssl), (Engine::Postgres, Some("db.example.com"), Some(5433), Some("me"), Some("app"), SslMode::Require));
        assert_eq!(pw.as_deref(), Some("p@ss:word"));
        assert_eq!(p.secret, None, "the password is not in the profile");
        let (r, pw) = parse_url("redis://:secret@cache:6379/2").unwrap();
        assert_eq!((r.engine, r.redis_db, pw.as_deref(), r.user), (Engine::Redis, Some(2), Some("secret"), None));
        let (s, _) = parse_url("sqlite:///data/app.db").unwrap();
        assert_eq!((s.engine, s.path.as_deref(), s.name.as_str()), (Engine::Sqlite, Some(Path::new("/data/app.db")), "app.db"));
        assert!(parse_url("ftp://x").is_err() && parse_url("nope").is_err());
        assert_eq!(parse_url("mysql://root@localhost/").unwrap().1, None);
    }

    #[test]
    fn save_refuses_secret_fields() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("db/connections.toml");
        let mut p = Profile::new("a1", "dev", Engine::Postgres);
        p.secret = Some("hunter2".into());
        assert!(save(&file, &[p.clone()]).unwrap_err().contains("trousseau"));
        p.secret = Some("db/a1".into());
        p.host = Some("postgres://me:hunter2@host".into());
        assert!(save(&file, &[p.clone()]).is_err());
        p.host = Some("localhost".into());
        save(&file, &[p.clone()]).unwrap();
        assert_eq!(load(&file).unwrap(), [p]);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("hunter2"));
        assert_eq!(load(&dir.path().join("none.toml")).unwrap(), []);
    }
}
