//! MySQL and MariaDB by `mysql_async` in the text protocol: values come as the server formats them, rows are read from
//! the socket only when asked for (a paused result makes the server wait), and a query stops by `KILL QUERY` from a
//! second connection.
use absinthe_i18n::tr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use mysql_async::prelude::Queryable;
use mysql_async::{Conn, Opts, OptsBuilder, Row as MyRow, SslOpts, Value};
use tokio::sync::mpsc;

use crate::driver::*;
use crate::profile::{Profile, SslMode};
use crate::result::*;
use crate::tls::default_ssl;
use crate::Dialect;

pub struct MySqlSession {
    conn: Arc<tokio::sync::Mutex<Conn>>,
    opts: Opts,
    id: u32,
    dialect: Dialect,
    previous: Mutex<Option<Arc<Stop>>>,
}

fn fail(e: mysql_async::Error) -> DbError {
    DbError::new(match &e {
        mysql_async::Error::Server(s) => s.message.clone(),
        other => other.to_string(),
    })
}

fn opts(p: &Profile, password: Option<&str>, ssl: SslMode) -> Opts {
    let mut ssl_opts = None;
    match ssl {
        SslMode::Disable => {}
        SslMode::Prefer | SslMode::Require => ssl_opts = Some(SslOpts::default().with_danger_accept_invalid_certs(true).with_danger_skip_domain_validation(true)),
        SslMode::VerifyFull => ssl_opts = Some(p.ca.iter().fold(SslOpts::default(), |o, ca| o.with_root_certs(vec![ca.clone().into()]))),
    }
    OptsBuilder::default()
        .ip_or_hostname(p.host.clone().unwrap_or_else(|| "localhost".into()))
        .tcp_port(p.port.unwrap_or(3306))
        .user(p.user.clone())
        .pass(password.map(String::from))
        .db_name(p.database.clone())
        .ssl_opts(ssl_opts)
        .into()
}

pub async fn connect(p: &Profile, password: Option<&str>) -> Result<MySqlSession, DbError> {
    let host = p.host.clone().unwrap_or_else(|| "localhost".into());
    let ssl = if p.ssl == SslMode::Prefer { default_ssl(&host, p.ssh.is_some()) } else { p.ssl };
    let mut used = opts(p, password, ssl);
    let mut conn = match Conn::new(used.clone()).await {
        Ok(c) => c,
        // `prefer` on this computer: a server without TLS is used as it is.
        Err(_) if p.ssl == SslMode::Prefer && ssl == SslMode::Prefer => {
            used = opts(p, password, SslMode::Disable);
            Conn::new(used.clone()).await.map_err(fail)?
        }
        Err(e) => return Err(fail(e)),
    };
    if p.read_only {
        conn.query_drop("SET SESSION TRANSACTION READ ONLY").await.map_err(fail)?;
    }
    let version: Option<String> = conn.query_first("select version()").await.map_err(fail)?;
    let dialect = if version.is_some_and(|v| v.to_lowercase().contains("mariadb")) { Dialect::MariaDb } else { Dialect::MySql };
    let id = conn.id();
    Ok(MySqlSession { conn: Arc::new(tokio::sync::Mutex::new(conn)), opts: used, id, dialect, previous: Mutex::new(None) })
}

fn cell(v: &Value) -> Cell {
    match v {
        Value::NULL => Cell::Null,
        Value::Bytes(b) => Cell::text(String::from_utf8_lossy(b)),
        other => Cell::text(other.as_sql(true).trim_matches('\'').to_string()),
    }
}

/// `KILL QUERY` from a second connection.
async fn kill(opts: Opts, id: u32) {
    if let Ok(mut c) = Conn::new(opts).await {
        let _ = c.query_drop(format!("KILL QUERY {id}")).await;
        let _ = c.disconnect().await;
    }
}

async fn stream(conn: Arc<tokio::sync::Mutex<Conn>>, sql: String, tx: mpsc::Sender<Event>, stop: Arc<Stop>) {
    let mut conn = conn.lock().await;
    if stop.is_raised() {
        return;
    }
    let mut result = match conn.query_iter(&sql).await {
        Ok(r) => r,
        Err(e) => {
            stop.finish();
            let f = fail(e);
            stop.send(&tx, Event::Failed { message: f.message, position: None }).await;
            return;
        }
    };
    let columns: Vec<Column> = result.columns_ref().iter().map(|c| Column { name: c.name_str().into_owned(), ty: format!("{:?}", c.column_type()).to_lowercase() }).collect();
    let mut stopped = !columns.is_empty() && !stop.send(&tx, Event::Columns(columns)).await;
    let (mut batch, mut since) = (Vec::new(), std::time::Instant::now());
    while !stopped {
        match result.next().await {
            Ok(Some(row)) => {
                let row: MyRow = row;
                batch.push((0..row.len()).map(|i| row.as_ref(i).map_or(Cell::Null, cell)).collect::<Row>());
                if batch.len() >= BATCH_ROWS || since.elapsed() >= BATCH_TIME {
                    stopped = !stop.send(&tx, Event::Rows(std::mem::take(&mut batch))).await;
                    since = std::time::Instant::now();
                }
            }
            Ok(None) => break,
            Err(e) => {
                stop.finish();
                if !stop.is_raised() {
                    let f = fail(e);
                    stop.send(&tx, Event::Failed { message: f.message, position: None }).await;
                }
                return;
            }
        }
    }
    if stopped {
        // The query was killed: read what is left of it (an error packet) so the next statement starts clean.
        while let Ok(Some(_)) = result.next().await {}
        return;
    }
    let affected = result.columns_ref().is_empty().then(|| result.affected_rows());
    drop(result);
    stop.finish();
    if !batch.is_empty() && !stop.send(&tx, Event::Rows(batch)).await {
        return;
    }
    stop.send(&tx, Event::Done { affected }).await;
}

#[async_trait]
impl DbSession for MySqlSession {
    fn dialect(&self) -> Dialect {
        self.dialect
    }

    async fn execute(&self, sql: &str) -> Result<QueryHandle, DbError> {
        let stop = Arc::new(Stop::default());
        if let Some(old) = self.previous.lock().unwrap().replace(stop.clone()) {
            old.raise();
            if !old.is_finished() {
                tokio::spawn(kill(self.opts.clone(), self.id));
            }
        }
        let (tx, rx) = mpsc::channel(2);
        let (conn, text, flag) = (self.conn.clone(), sql.to_string(), stop.clone());
        tokio::spawn(async move {
            stream(conn, text, tx, flag.clone()).await;
            flag.finish();
        });
        let (opts, id, handle) = (self.opts.clone(), self.id, tokio::runtime::Handle::try_current().ok());
        Ok(QueryHandle::new(rx, Box::new(move || {
            stop.raise();
            if let Some(h) = handle.as_ref().filter(|_| !stop.is_finished()) {
                h.spawn(kill(opts.clone(), id));
            }
        })))
    }

    async fn children(&self, path: &[String]) -> Result<Vec<Node>, DbError> {
        children(&mut *self.conn.lock().await, path).await
    }

    async fn table(&self, path: &[String]) -> Result<TableInfo, DbError> {
        table(&mut *self.conn.lock().await, path).await
    }
}

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
}

fn ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

async fn strings(conn: &mut Conn, sql: &str) -> Result<Vec<Vec<Option<String>>>, DbError> {
    let rows: Vec<MyRow> = conn.query(sql).await.map_err(fail)?;
    Ok(rows.iter().map(|r| (0..r.len()).map(|i| r.as_ref(i).and_then(|v| if let Cell::Text { text } = cell(v) { Some(text) } else { None })).collect()).collect())
}

fn node(path: Vec<String>, kind: NodeKind, label: &str, detail: Option<String>, count: Option<u64>) -> Node {
    Node { path, kind, label: label.to_string(), detail, count }
}

async fn children(conn: &mut Conn, path: &[String]) -> Result<Vec<Node>, DbError> {
    let at = |extra: &str| path.iter().cloned().chain([extra.to_string()]).collect::<Vec<_>>();
    match path {
        [] => {
            let rows = strings(conn, "select schema_name from information_schema.schemata where schema_name not in ('information_schema','mysql','performance_schema','sys') order by 1").await?;
            Ok(rows.into_iter().flatten().flatten().map(|s| node(vec![s.clone()], NodeKind::Database, &s, None, None)).collect())
        }
        [db] => {
            let d = lit(db);
            let rows = strings(
                conn,
                &format!(
                    "select (select count(*) from information_schema.tables where table_schema = {d} and table_type = 'BASE TABLE'),
                            (select count(*) from information_schema.views where table_schema = {d}),
                            (select count(*) from information_schema.routines where routine_schema = {d})"
                ),
            )
            .await?;
            let counts: Vec<u64> = rows.first().map(|r| r.iter().map(|c| c.as_deref().and_then(|c| c.parse().ok()).unwrap_or(0)).collect()).unwrap_or_default();
            Ok(["Tables", "Views", "Functions"].iter().enumerate().map(|(i, k)| node(at(k), NodeKind::Folder, k, None, counts.get(i).copied())).collect())
        }
        [db, folder] => {
            let d = lit(db);
            let (sql, kind) = match folder.as_str() {
                "Tables" => (format!("select table_name, null from information_schema.tables where table_schema = {d} and table_type = 'BASE TABLE' order by 1"), NodeKind::Table),
                "Views" => (format!("select table_name, null from information_schema.views where table_schema = {d} order by 1"), NodeKind::View),
                "Functions" => (format!("select routine_name, routine_type from information_schema.routines where routine_schema = {d} order by 1"), NodeKind::Function),
                _ => return Ok(Vec::new()),
            };
            Ok(strings(conn, &sql).await?.into_iter().filter_map(|r| r[0].clone().map(|n| (n, r[1].clone()))).map(|(n, t)| node(at(&n), kind, &n, t, None)).collect())
        }
        [db, folder, name] if folder == "Tables" || folder == "Views" => {
            let sql = format!("select column_name, column_type from information_schema.columns where table_schema = {} and table_name = {} order by ordinal_position", lit(db), lit(name));
            Ok(strings(conn, &sql).await?.into_iter().filter_map(|r| r[0].clone().map(|n| (n, r[1].clone()))).map(|(n, t)| node(at(&n), NodeKind::Column, &n, t, None)).collect())
        }
        _ => Ok(Vec::new()),
    }
}

async fn table(conn: &mut Conn, path: &[String]) -> Result<TableInfo, DbError> {
    let [db, _, name] = path else { return Err(DbError::new(tr!("rs.db.mysql.table_path_expected_database_tables"))) };
    let (d, n) = (lit(db), lit(name));
    let columns = strings(conn, &format!("select column_name, column_type, is_nullable, column_default, column_key from information_schema.columns where table_schema = {d} and table_name = {n} order by ordinal_position"))
        .await?
        .into_iter()
        .map(|r| ColumnInfo { name: r[0].clone().unwrap_or_default(), ty: r[1].clone().unwrap_or_default(), nullable: r[2].as_deref() == Some("YES"), default: r[3].clone(), pk: r[4].as_deref() == Some("PRI") })
        .collect();
    let indexes = strings(conn, &format!("select index_name, min(non_unique), group_concat(column_name order by seq_in_index) from information_schema.statistics where table_schema = {d} and table_name = {n} group by index_name order by index_name"))
        .await?
        .into_iter()
        .map(|r| IndexInfo { name: r[0].clone().unwrap_or_default(), unique: r[1].as_deref() == Some("0"), columns: r[2].clone().unwrap_or_default().split(',').map(String::from).collect() })
        .collect();
    let foreign_keys = strings(
        conn,
        &format!(
            "select group_concat(column_name order by ordinal_position), min(referenced_table_name), group_concat(referenced_column_name order by ordinal_position)
             from information_schema.key_column_usage where table_schema = {d} and table_name = {n} and referenced_table_name is not null group by constraint_name order by constraint_name"
        ),
    )
    .await?
    .into_iter()
    .map(|r| ForeignKey { columns: r[0].clone().unwrap_or_default().split(',').map(String::from).collect(), target: r[1].clone().unwrap_or_default(), target_columns: r[2].clone().unwrap_or_default().split(',').map(String::from).collect() })
    .collect();
    let ddl = strings(conn, &format!("show create table {}.{}", ident(db), ident(name))).await?.first().and_then(|r| r.get(1).cloned().flatten()).unwrap_or_default();
    Ok(TableInfo { columns, indexes, foreign_keys, ddl })
}
