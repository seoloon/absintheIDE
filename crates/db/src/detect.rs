//! Connections the project suggests: `DATABASE_URL` / `REDIS_URL` of its `.env*` files, Compose services of known
//! images, SQLite files (by their header). Suggestions only: nothing connects before the user adds one, and a
//! password found in an address is dropped (the user types it, or it goes to the keychain on adding).
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::profile::{parse_url, Engine, Profile};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// Where it comes from: `.env`, `compose.yaml › db`, `data/app.db`.
    pub source: String,
    pub profile: Profile,
    /// The address carried a password (to be asked again, never kept here).
    pub had_password: bool,
}

const ENV_FILES: [&str; 4] = [".env", ".env.local", ".env.development", ".env.dev"];
const VARS: [&str; 5] = ["DATABASE_URL", "REDIS_URL", "POSTGRES_URL", "MYSQL_URL", "MARIADB_URL"];

fn unquote(v: &str) -> &str {
    v.trim().trim_matches(|c| c == '"' || c == '\'')
}

/// The suggestions of one `.env` file's text.
pub fn from_dotenv(file: &str, text: &str) -> Vec<Suggestion> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("export ").or(Some(l.trim())).and_then(|l| l.split_once('=')))
        .filter(|(k, _)| VARS.contains(&k.trim()))
        .filter_map(|(k, v)| {
            let (mut profile, password) = parse_url(unquote(v)).ok()?;
            profile.name = format!("{} ({})", profile.database.clone().or(profile.host.clone()).unwrap_or_else(|| k.trim().to_string()), file);
            Some(Suggestion { source: format!("{file} › {}", k.trim()), profile, had_password: password.is_some() })
        })
        .collect()
}

/// A Compose service's image: the engine and its usual port.
pub fn engine_for_image(image: &str) -> Option<(Engine, u16)> {
    let name = image.rsplit('/').next()?.split([':', '@']).next()?;
    Some(match name {
        "postgres" | "postgis" | "timescaledb" | "pgvector" => (Engine::Postgres, 5432),
        "mysql" | "percona" => (Engine::Mysql, 3306),
        "mariadb" => (Engine::Mariadb, 3306),
        "redis" | "valkey" | "keydb" => (Engine::Redis, 6379),
        _ => return None,
    })
}

/// A Compose service: its name and image.
pub type Service = (String, Option<String>);

pub fn from_compose(file: &str, services: &[Service]) -> Vec<Suggestion> {
    services
        .iter()
        .filter_map(|(name, image)| {
            let (engine, port) = engine_for_image(image.as_deref()?)?;
            let mut p = Profile::new("", name, engine);
            (p.host, p.port) = (Some("127.0.0.1".into()), Some(port));
            p.user = Some(match engine {
                Engine::Postgres => "postgres",
                Engine::Redis => "",
                _ => "root",
            })
            .filter(|u| !u.is_empty())
            .map(String::from);
            Some(Suggestion { source: format!("{file} › {name}"), profile: p, had_password: false })
        })
        .collect()
}

pub fn is_sqlite(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"SQLite format 3\0"
}

const SKIP: [&str; 7] = ["node_modules", "target", ".git", "dist", "build", ".venv", "vendor"];

/// SQLite files of the project: two levels deep, at most 20, by extension and then by header.
pub fn sqlite_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten().take(500) {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if depth < 2 && !SKIP.contains(&name.as_str()) && !name.starts_with('.') {
                    walk(&p, depth + 1, out);
                }
            } else if out.len() < 20 && [".db", ".sqlite", ".sqlite3", ".db3"].iter().any(|x| name.ends_with(x)) && is_sqlite(&p) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

pub fn from_sqlite(root: &Path, file: &Path) -> Suggestion {
    let rel = file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('\\', "/");
    let mut p = Profile::new("", file.file_name().and_then(|n| n.to_str()).unwrap_or("sqlite"), Engine::Sqlite);
    p.path = Some(file.to_path_buf());
    Suggestion { source: rel, profile: p, had_password: false }
}

/// Everything the project suggests, without opening any connection.
pub fn detect(root: &Path, compose: Option<(&str, &[Service])>) -> Vec<Suggestion> {
    let mut out = Vec::new();
    for f in ENV_FILES {
        if let Ok(text) = std::fs::read_to_string(root.join(f)) {
            out.extend(from_dotenv(f, &text));
        }
    }
    if let Some((file, services)) = compose {
        out.extend(from_compose(file, services));
    }
    out.extend(sqlite_files(root).iter().map(|f| from_sqlite(root, f)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_and_compose_suggestions() {
        let env = "# c\nDATABASE_URL=\"postgres://app:s3cret@localhost:5432/shop\"\nexport REDIS_URL=redis://:pw@localhost:6379/1\nOTHER=1\nDATABASE_URL=nonsense\n";
        let s = from_dotenv(".env", env);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].profile.engine, s[0].profile.port, s[0].profile.database.as_deref(), s[0].had_password), (Engine::Postgres, Some(5432), Some("shop"), true));
        assert_eq!((s[1].profile.engine, s[1].profile.redis_db), (Engine::Redis, Some(1)));
        // The password goes nowhere in a suggestion.
        assert!(!serde_json::to_string(&s).unwrap().contains("s3cret"));
        let c = from_compose("compose.yaml", &[("db".into(), Some("postgres:17-alpine".into())), ("web".into(), Some("nginx".into())), ("cache".into(), Some("docker.io/library/redis:7".into())), ("x".into(), None)]);
        assert_eq!(c.iter().map(|s| (s.profile.name.as_str(), s.profile.engine)).collect::<Vec<_>>(), [("db", Engine::Postgres), ("cache", Engine::Redis)]);
        assert_eq!(engine_for_image("mariadb:11"), Some((Engine::Mariadb, 3306)));
    }

    #[test]
    fn sqlite_files_found_by_header_not_name_alone() {
        let d = tempfile::tempdir().unwrap();
        let conn = rusqlite::Connection::open(d.path().join("app.db")).unwrap();
        conn.execute("create table t(a)", []).unwrap();
        drop(conn);
        std::fs::write(d.path().join("fake.db"), "not a database").unwrap();
        std::fs::create_dir(d.path().join("node_modules")).unwrap();
        let found = detect(d.path(), None);
        assert_eq!(found.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["app.db"]);
    }
}
