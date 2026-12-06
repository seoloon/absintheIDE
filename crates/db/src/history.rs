//! The statements the user ran, per connection: kept in a SQLite file of the IDE, secrets masked before they get there.
use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use crate::sql::mask_secrets;
use crate::Dialect;

const KEEP: i64 = 10_000;

pub struct History(Connection);

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub stmt: String,
    pub at: i64,
    pub duration_ms: u64,
    pub rows: Option<u64>,
    pub status: String,
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<History> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let c = Connection::open(path)?;
        c.execute_batch("create table if not exists history(id integer primary key, conn text not null, stmt text not null, at integer not null, duration_ms integer not null, rows integer, status text not null); create index if not exists history_conn on history(conn, id);")?;
        Ok(History(c))
    }

    /// `e.stmt` is stored masked (`mask_secrets`); only the last `KEEP` entries of `conn` are kept.
    pub fn record(&self, conn: &str, dialect: Dialect, e: &Entry) -> rusqlite::Result<()> {
        self.0.execute("insert into history(conn, stmt, at, duration_ms, rows, status) values (?1, ?2, ?3, ?4, ?5, ?6)", (conn, mask_secrets(dialect, &e.stmt), e.at, e.duration_ms as i64, e.rows.map(|r| r as i64), &e.status))?;
        self.0.execute("delete from history where conn = ?1 and id <= (select id from history where conn = ?1 order by id desc limit 1 offset ?2)", (conn, KEEP))?;
        Ok(())
    }

    /// Newest first; `filter`: a part of the statement, case ignored.
    pub fn search(&self, conn: &str, filter: &str, limit: usize) -> rusqlite::Result<Vec<Entry>> {
        let like = format!("%{}%", filter.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut stmt = self.0.prepare("select stmt, at, duration_ms, rows, status from history where conn = ?1 and stmt like ?2 escape '\\' order by id desc limit ?3")?;
        let rows = stmt.query_map((conn, like, limit as i64), |r| Ok(Entry { stmt: r.get(0)?, at: r.get(1)?, duration_ms: r.get::<_, i64>(2)? as u64, rows: r.get::<_, Option<i64>>(3)?.map(|n| n as u64), status: r.get(4)? }))?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(stmt: &str, at: i64) -> Entry {
        Entry { stmt: stmt.into(), at, duration_ms: 1, rows: None, status: "ok".into() }
    }

    #[test]
    fn masks_secret_literals() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.sqlite");
        let h = History::open(&file).unwrap();
        h.record("c1", Dialect::Postgres, &entry("ALTER USER u PASSWORD 'hunter2'", 1)).unwrap();
        h.record("c1", Dialect::Postgres, &entry("select 'postgres://me:hunter2@h/db'", 2)).unwrap();
        h.record("c2", Dialect::Postgres, &entry("select 1", 3)).unwrap();
        drop(h);
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"hunter2"), "the secret is nowhere in the file");
        let h = History::open(&file).unwrap();
        let all = h.search("c1", "", 10).unwrap();
        assert_eq!((all.len(), all[0].stmt.as_str()), (2, "select 'postgres://me:***@h/db'"));
        assert_eq!(h.search("c1", "ALTER", 10).unwrap()[0].stmt, "ALTER USER u PASSWORD '***'");
        assert!(h.search("c2", "100%", 10).unwrap().is_empty(), "a % is literal in the filter");
    }

    #[test]
    fn keeps_the_last_ten_thousand_per_connection() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::open(&dir.path().join("h.sqlite")).unwrap();
        h.0.execute_batch("begin; with recursive n(i) as (select 1 union all select i+1 from n where i < 10005) insert into history(conn, stmt, at, duration_ms, rows, status) select 'c', 's' || i, i, 0, null, 'ok' from n; commit;").unwrap();
        h.record("c", Dialect::Sqlite, &entry("last", 99)).unwrap();
        let n: i64 = h.0.query_row("select count(*) from history where conn = 'c'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, KEEP);
        assert_eq!(h.search("c", "", 1).unwrap()[0].stmt, "last");
    }
}
