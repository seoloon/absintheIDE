//! SQLite, compiled into the IDE (`rusqlite`, `bundled`): nothing to install. Blocking calls run on the blocking pool;
//! a statement stops by `interrupt()`.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use async_trait::async_trait;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, InterruptHandle, OpenFlags};
use tokio::sync::mpsc;

use crate::driver::*;
use crate::result::*;
use crate::Dialect;

pub struct SqliteSession {
    conn: Arc<Mutex<Connection>>,
    interrupt: Arc<InterruptHandle>,
    /// Stops the statement this session last started (a paused one holds the connection).
    previous: Mutex<Option<Arc<AtomicBool>>>,
}

/// `read_only`: opened so that the engine itself refuses any write.
pub fn open(path: &Path, read_only: bool) -> Result<SqliteSession, DbError> {
    let flags = if read_only { OpenFlags::SQLITE_OPEN_READ_ONLY } else { OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE };
    let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(fail)?;
    Ok(SqliteSession { interrupt: Arc::new(conn.get_interrupt_handle()), conn: Arc::new(Mutex::new(conn)), previous: Mutex::new(None) })
}

fn fail(e: rusqlite::Error) -> DbError {
    let position = match &e {
        rusqlite::Error::SqlInputError { offset, .. } => usize::try_from(*offset).ok(),
        _ => None,
    };
    DbError { message: e.to_string(), position }
}

fn cell(v: ValueRef) -> Cell {
    match v {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(i) => Cell::text(i.to_string()),
        ValueRef::Real(f) => Cell::text(format!("{f:?}")),
        ValueRef::Text(t) => Cell::text(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => {
            let hex: String = b.iter().take(64).map(|x| format!("{x:02X}")).collect();
            Cell::text(format!("x'{hex}{}'", if b.len() > 64 { "…" } else { "" }))
        }
    }
}

/// Sends `ev`, waiting while the channel is full (the reader paused) unless `stop` is raised: false then.
fn send(tx: &mpsc::Sender<Event>, mut ev: Event, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        match tx.try_send(ev) {
            Ok(()) => return true,
            Err(mpsc::error::TrySendError::Closed(_)) => return false,
            Err(mpsc::error::TrySendError::Full(back)) => {
                ev = back;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }
}

fn run(conn: Arc<Mutex<Connection>>, sql: String, tx: mpsc::Sender<Event>, stop: Arc<AtomicBool>) {
    let conn = conn.lock().unwrap();
    let outcome = (|| -> Result<Option<u64>, rusqlite::Error> {
        let mut stmt = conn.prepare(&sql)?;
        if stmt.column_count() == 0 {
            return stmt.execute([]).map(|n| Some(n as u64));
        }
        let columns = stmt.columns().map(|c| Column { name: c.name().to_string(), ty: c.decl_type().unwrap_or("").to_string() }).collect::<Vec<_>>();
        let n = columns.len();
        if !send(&tx, Event::Columns(columns), &stop) {
            return Ok(None);
        }
        let mut rows = stmt.query([])?;
        let (mut batch, mut since) = (Vec::new(), Instant::now());
        while let Some(row) = rows.next()? {
            batch.push((0..n).map(|i| row.get_ref(i).map(cell)).collect::<Result<Row, _>>()?);
            if batch.len() >= BATCH_ROWS || since.elapsed() >= BATCH_TIME {
                if !send(&tx, Event::Rows(std::mem::take(&mut batch)), &stop) {
                    return Ok(None);
                }
                since = Instant::now();
            }
        }
        if !batch.is_empty() && !send(&tx, Event::Rows(batch), &stop) {
            return Ok(None);
        }
        Ok(None)
    })();
    match outcome {
        Ok(affected) => {
            send(&tx, Event::Done { affected }, &stop);
        }
        // Stopped by the user: the handle already says so.
        Err(_) if stop.load(Ordering::Relaxed) => {}
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::OperationInterrupted => {}
        Err(e) => {
            let f = fail(e);
            send(&tx, Event::Failed { message: f.message, position: f.position }, &stop);
        }
    }
}

#[async_trait]
impl DbSession for SqliteSession {
    fn dialect(&self) -> Dialect {
        Dialect::Sqlite
    }

    async fn execute(&self, sql: &str) -> Result<QueryHandle, DbError> {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.previous.lock().unwrap().replace(stop.clone()) {
            old.store(true, Ordering::Relaxed);
            self.interrupt.interrupt();
        }
        let (tx, rx) = mpsc::channel(2);
        let (conn, sql) = (self.conn.clone(), sql.to_string());
        let flag = stop.clone();
        tokio::task::spawn_blocking(move || run(conn, sql, tx, flag));
        let interrupt = self.interrupt.clone();
        Ok(QueryHandle::new(rx, Box::new(move || {
            stop.store(true, Ordering::Relaxed);
            interrupt.interrupt();
        })))
    }

    async fn children(&self, path: &[String]) -> Result<Vec<Node>, DbError> {
        let (conn, path) = (self.conn.clone(), path.to_vec());
        tokio::task::spawn_blocking(move || children(&conn.lock().unwrap(), &path).map_err(fail)).await.map_err(|e| DbError::new(e.to_string()))?
    }

    async fn table(&self, path: &[String]) -> Result<TableInfo, DbError> {
        let (conn, path) = (self.conn.clone(), path.to_vec());
        tokio::task::spawn_blocking(move || table(&conn.lock().unwrap(), &path).map_err(fail)).await.map_err(|e| DbError::new(e.to_string()))?
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn children(conn: &Connection, path: &[String]) -> Result<Vec<Node>, rusqlite::Error> {
    let node = |path: Vec<String>, kind, label: &str, detail: Option<String>| Node { path, kind, label: label.to_string(), detail, count: None };
    match path {
        [] => Ok(["Tables", "Views"].map(|f| node(vec![f.to_string()], NodeKind::Folder, f, None)).to_vec()),
        [folder] if folder == "Tables" || folder == "Views" => {
            let (kind, ty) = if folder == "Tables" { (NodeKind::Table, "table") } else { (NodeKind::View, "view") };
            let mut stmt = conn.prepare("select name from sqlite_schema where type = ?1 and name not like 'sqlite_%' order by name")?;
            let names = stmt.query_map([ty], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            Ok(names.into_iter().map(|n| node(vec![folder.clone(), n.clone()], kind, &n, None)).collect())
        }
        [folder, name] if folder == "Tables" || folder == "Views" => {
            let mut stmt = conn.prepare(&format!("pragma table_info({})", quote(name)))?;
            let cols = stmt.query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            Ok(cols.into_iter().map(|(c, ty)| node(vec![folder.clone(), name.clone(), c.clone()], NodeKind::Column, &c, Some(ty))).collect())
        }
        _ => Ok(Vec::new()),
    }
}

fn table(conn: &Connection, path: &[String]) -> Result<TableInfo, rusqlite::Error> {
    let name = path.get(1).or(path.first()).cloned().unwrap_or_default();
    let q = quote(&name);
    let mut stmt = conn.prepare(&format!("pragma table_info({q})"))?;
    let columns = stmt
        .query_map([], |r| Ok(ColumnInfo { name: r.get(1)?, ty: r.get(2)?, nullable: r.get::<_, i64>(3)? == 0, default: r.get(4)?, pk: r.get::<_, i64>(5)? > 0 }))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(&format!("pragma index_list({q})"))?;
    let listed = stmt.query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0)))?.collect::<Result<Vec<_>, _>>()?;
    let mut indexes = Vec::new();
    for (index, unique) in listed {
        let mut stmt = conn.prepare(&format!("pragma index_info({})", quote(&index)))?;
        let columns = stmt.query_map([], |r| r.get::<_, String>(2))?.collect::<Result<Vec<_>, _>>()?;
        indexes.push(IndexInfo { name: index, unique, columns });
    }
    let mut stmt = conn.prepare(&format!("pragma foreign_key_list({q})"))?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?)))?.collect::<Result<Vec<_>, _>>()?;
    let mut foreign_keys: Vec<ForeignKey> = Vec::new();
    let mut last = None;
    for (id, target, from, to) in rows {
        // The rows of one key share an `id`, one per column.
        if last != Some(id) {
            foreign_keys.push(ForeignKey { columns: vec![], target, target_columns: vec![] });
            last = Some(id);
        }
        let fk = foreign_keys.last_mut().unwrap();
        fk.columns.push(from);
        fk.target_columns.extend(to);
    }
    let ddl = conn.query_row("select sql from sqlite_schema where name = ?1", [&name], |r| r.get::<_, Option<String>>(0)).unwrap_or(None).unwrap_or_default();
    Ok(TableInfo { columns, indexes, foreign_keys, ddl })
}
