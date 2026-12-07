//! PostgreSQL by `tokio-postgres` in the simple query protocol: the server formats every value as text, so any type
//! (enums, arrays, `numeric`, `jsonb`, `interval`…) shows as in `psql`. Results stream; a query stops by a cancel request.
use absinthe_i18n::tr;
use std::sync::Arc;
use std::sync::Mutex;

use async_trait::async_trait;
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_postgres::{Client, Config, SimpleQueryMessage};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::driver::*;
use crate::profile::{Profile, SslMode};
use crate::result::*;
use crate::tls::{client_config, default_ssl};
use crate::Dialect;

pub struct PgSession {
    client: Arc<Client>,
    tls: MakeRustlsConnect,
    previous: Mutex<Option<Arc<Stop>>>,
}

fn fail(e: tokio_postgres::Error, sql: Option<&str>) -> DbError {
    match e.as_db_error() {
        Some(db) => {
            // The server counts characters from 1.
            let position = match (db.position(), sql) {
                (Some(tokio_postgres::error::ErrorPosition::Original(n)), Some(sql)) => sql.char_indices().nth((*n as usize).saturating_sub(1)).map(|(i, _)| i),
                _ => None,
            };
            DbError { message: db.message().to_string(), position }
        }
        None => DbError::new(e.to_string()),
    }
}

/// `read_only`: the connection itself refuses writes (the server enforces it, not the interface).
pub async fn connect(p: &Profile, password: Option<&str>) -> Result<PgSession, DbError> {
    let host = p.host.clone().unwrap_or_else(|| "localhost".into());
    let ssl = if p.ssl == SslMode::Prefer && p.host.is_some() { default_ssl(&host, p.ssh.is_some()) } else { p.ssl };
    let mut cfg = Config::new();
    cfg.host(&host).port(p.port.unwrap_or(5432)).connect_timeout(std::time::Duration::from_secs(10));
    cfg.ssl_mode(match ssl {
        SslMode::Disable => tokio_postgres::config::SslMode::Disable,
        SslMode::Prefer => tokio_postgres::config::SslMode::Prefer,
        SslMode::Require | SslMode::VerifyFull => tokio_postgres::config::SslMode::Require,
    });
    if let Some(u) = &p.user {
        cfg.user(u);
    }
    if let Some(d) = &p.database {
        cfg.dbname(d);
    }
    if let Some(pw) = password {
        cfg.password(pw);
    }
    if p.read_only {
        cfg.options("-c default_transaction_read_only=on");
    }
    let tls = MakeRustlsConnect::new(client_config(ssl, p.ca.as_deref())?);
    let (client, connection) = cfg.connect(tls.clone()).await.map_err(|e| fail(e, None))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(PgSession { client: Arc::new(client), tls, previous: Mutex::new(None) })
}

#[async_trait]
impl DbSession for PgSession {
    fn dialect(&self) -> Dialect {
        Dialect::Postgres
    }

    async fn execute(&self, sql: &str) -> Result<QueryHandle, DbError> {
        let stop = Arc::new(Stop::default());
        if let Some(old) = self.previous.lock().unwrap().replace(stop.clone()) {
            old.raise();
            if !old.is_finished() {
                self.cancel_on_server();
            }
        }
        let (tx, rx) = mpsc::channel(2);
        let (client, text, flag) = (self.client.clone(), sql.to_string(), stop.clone());
        tokio::spawn(async move {
            stream(client, text, tx, flag.clone()).await;
            flag.finish();
        });
        let (token, tls, handle) = (self.client.cancel_token(), self.tls.clone(), tokio::runtime::Handle::try_current().ok());
        Ok(QueryHandle::new(rx, Box::new(move || {
            stop.raise();
            if let Some(h) = handle.as_ref().filter(|_| !stop.is_finished()) {
                let (token, tls) = (token.clone(), tls.clone());
                h.spawn(async move {
                    let _ = token.cancel_query(tls).await;
                });
            }
        })))
    }

    async fn children(&self, path: &[String]) -> Result<Vec<Node>, DbError> {
        children(&self.client, path).await
    }

    async fn table(&self, path: &[String]) -> Result<TableInfo, DbError> {
        table(&self.client, path).await
    }
}

impl PgSession {
    fn cancel_on_server(&self) {
        let (token, tls) = (self.client.cancel_token(), self.tls.clone());
        tokio::spawn(async move {
            let _ = token.cancel_query(tls).await;
        });
    }
}

async fn stream(client: Arc<Client>, sql: String, tx: mpsc::Sender<Event>, stop: Arc<Stop>) {
    let mut rows = match client.simple_query_raw(&sql).await {
        Ok(r) => std::pin::pin!(r),
        Err(e) => {
            let f = fail(e, Some(&sql));
            stop.finish();
            stop.send(&tx, Event::Failed { message: f.message, position: f.position }).await;
            return;
        }
    };
    let (mut batch, mut since, mut affected) = (Vec::new(), std::time::Instant::now(), None);
    while let Some(msg) = rows.next().await {
        if stop.is_raised() {
            return;
        }
        match msg {
            Ok(SimpleQueryMessage::RowDescription(cols)) => {
                let cols = cols.iter().map(|c| Column { name: c.name().to_string(), ty: String::new() }).collect();
                if !stop.send(&tx, Event::Columns(cols)).await {
                    return;
                }
            }
            Ok(SimpleQueryMessage::Row(row)) => {
                batch.push((0..row.len()).map(|i| row.get(i).map_or(Cell::Null, Cell::text)).collect::<Row>());
                if batch.len() >= BATCH_ROWS || since.elapsed() >= BATCH_TIME {
                    if !stop.send(&tx, Event::Rows(std::mem::take(&mut batch))).await {
                        return;
                    }
                    since = std::time::Instant::now();
                }
            }
            Ok(SimpleQueryMessage::CommandComplete(n)) => affected = Some(n),
            Ok(_) => {}
            Err(e) => {
                // A statement stopped on purpose ends in an error: the handle already says « cancelled ».
                stop.finish();
                if !stop.is_raised() {
                    let f = fail(e, Some(&sql));
                    stop.send(&tx, Event::Failed { message: f.message, position: f.position }).await;
                }
                return;
            }
        }
    }
    if !batch.is_empty() && !stop.send(&tx, Event::Rows(batch)).await {
        return;
    }
    // Nothing is left to stop at the server from here on, even while the last event waits for the reader.
    stop.finish();
    stop.send(&tx, Event::Done { affected }).await;
}

async fn strings(client: &Client, sql: &str, params: &[&(dyn tokio_postgres::types::ToSql + Sync)]) -> Result<Vec<Vec<Option<String>>>, DbError> {
    let rows = client.query(sql, params).await.map_err(|e| fail(e, None))?;
    Ok(rows.iter().map(|r| (0..r.len()).map(|i| r.get::<_, Option<String>>(i)).collect()).collect())
}

fn node(path: Vec<String>, kind: NodeKind, label: &str, detail: Option<String>, count: Option<u64>) -> Node {
    Node { path, kind, label: label.to_string(), detail, count }
}

async fn children(client: &Client, path: &[String]) -> Result<Vec<Node>, DbError> {
    let at = |extra: &str| path.iter().cloned().chain([extra.to_string()]).collect::<Vec<_>>();
    match path {
        [] => {
            let rows = strings(client, "select nspname::text from pg_namespace where nspname not like 'pg\\_%' and nspname <> 'information_schema' order by 1", &[]).await?;
            Ok(rows.into_iter().flatten().flatten().map(|s| node(vec![s.clone()], NodeKind::Schema, &s, None, None)).collect())
        }
        [schema] => {
            let rows = strings(
                client,
                "select (select count(*) from pg_class c where c.relnamespace = n.oid and c.relkind in ('r','p'))::text,
                        (select count(*) from pg_class c where c.relnamespace = n.oid and c.relkind in ('v','m'))::text,
                        (select count(*) from pg_proc p where p.pronamespace = n.oid)::text,
                        (select count(*) from pg_class c where c.relnamespace = n.oid and c.relkind = 'S')::text
                 from pg_namespace n where n.nspname = $1",
                &[schema],
            )
            .await?;
            let counts: Vec<u64> = rows.first().map(|r| r.iter().map(|c| c.as_deref().and_then(|c| c.parse().ok()).unwrap_or(0)).collect()).unwrap_or_default();
            let kinds = ["Tables", "Views", "Functions", "Sequences"];
            Ok(kinds.iter().enumerate().map(|(i, k)| node(at(k), NodeKind::Folder, k, None, counts.get(i).copied())).collect())
        }
        [schema, folder] => {
            let (sql, kind) = match folder.as_str() {
                "Tables" => ("select c.relname::text, null::text from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = $1 and c.relkind in ('r','p') order by 1", NodeKind::Table),
                "Views" => ("select c.relname::text, null::text from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = $1 and c.relkind in ('v','m') order by 1", NodeKind::View),
                "Functions" => ("select p.proname::text, pg_get_function_identity_arguments(p.oid)::text from pg_proc p join pg_namespace n on n.oid = p.pronamespace where n.nspname = $1 order by 1", NodeKind::Function),
                "Sequences" => ("select c.relname::text, null::text from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = $1 and c.relkind = 'S' order by 1", NodeKind::Sequence),
                _ => return Ok(Vec::new()),
            };
            let rows = strings(client, sql, &[schema]).await?;
            Ok(rows.into_iter().filter_map(|r| r[0].clone().map(|n| (n, r[1].clone()))).map(|(n, d)| node(at(&n), kind, &n, d, None)).collect())
        }
        [schema, folder, name] if folder == "Tables" || folder == "Views" => {
            let rows = strings(
                client,
                "select a.attname::text, format_type(a.atttypid, a.atttypmod) from pg_attribute a join pg_class c on c.oid = a.attrelid join pg_namespace n on n.oid = c.relnamespace
                 where n.nspname = $1 and c.relname = $2 and a.attnum > 0 and not a.attisdropped order by a.attnum",
                &[schema, name],
            )
            .await?;
            Ok(rows.into_iter().filter_map(|r| r[0].clone().map(|n| (n, r[1].clone()))).map(|(n, t)| node(at(&n), NodeKind::Column, &n, t, None)).collect())
        }
        _ => Ok(Vec::new()),
    }
}

async fn table(client: &Client, path: &[String]) -> Result<TableInfo, DbError> {
    let [schema, _, name] = path else { return Err(DbError::new(tr!("rs.db.postgres.table_path_expected_schema_tables"))) };
    let rel = "(select c.oid from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = $1 and c.relname = $2)";
    let columns = strings(
        client,
        &format!(
            "select a.attname::text, format_type(a.atttypid, a.atttypmod), (not a.attnotnull)::text, pg_get_expr(d.adbin, d.adrelid),
                    exists(select 1 from pg_index i where i.indrelid = a.attrelid and i.indisprimary and a.attnum = any(i.indkey))::text
             from pg_attribute a left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
             where a.attrelid = {rel} and a.attnum > 0 and not a.attisdropped order by a.attnum"
        ),
        &[schema, name],
    )
    .await?;
    let columns: Vec<ColumnInfo> = columns
        .into_iter()
        .map(|r| ColumnInfo { name: r[0].clone().unwrap_or_default(), ty: r[1].clone().unwrap_or_default(), nullable: r[2].as_deref() == Some("true"), default: r[3].clone(), pk: r[4].as_deref() == Some("true") })
        .collect();
    let indexes = strings(
        client,
        &format!(
            "select ic.relname::text, i.indisunique::text, (select string_agg(a.attname, ',' order by k.ord) from unnest(i.indkey) with ordinality k(attnum, ord) join pg_attribute a on a.attrelid = i.indrelid and a.attnum = k.attnum)
             from pg_index i join pg_class ic on ic.oid = i.indexrelid where i.indrelid = {rel} order by 1"
        ),
        &[schema, name],
    )
    .await?
    .into_iter()
    .map(|r| IndexInfo { name: r[0].clone().unwrap_or_default(), unique: r[1].as_deref() == Some("true"), columns: r[2].clone().unwrap_or_default().split(',').map(String::from).collect() })
    .collect();
    let fk_rows = strings(
        client,
        &format!(
            "select (select string_agg(a.attname, ',' order by k.ord) from unnest(c.conkey) with ordinality k(attnum, ord) join pg_attribute a on a.attrelid = c.conrelid and a.attnum = k.attnum),
                    c.confrelid::regclass::text,
                    (select string_agg(a.attname, ',' order by k.ord) from unnest(c.confkey) with ordinality k(attnum, ord) join pg_attribute a on a.attrelid = c.confrelid and a.attnum = k.attnum)
             from pg_constraint c where c.conrelid = {rel} and c.contype = 'f' order by c.conname"
        ),
        &[schema, name],
    )
    .await?;
    let split = |s: Option<String>| s.unwrap_or_default().split(',').map(String::from).collect::<Vec<_>>();
    let foreign_keys = fk_rows.into_iter().map(|r| ForeignKey { columns: split(r[0].clone()), target: r[1].clone().unwrap_or_default(), target_columns: split(r[2].clone()) }).collect();
    let constraints = strings(client, &format!("select 'constraint ' || quote_ident(conname) || ' ' || pg_get_constraintdef(oid) from pg_constraint where conrelid = {rel} order by contype desc, conname"), &[schema, name]).await?;
    let mut lines: Vec<String> = columns
        .iter()
        .map(|c| format!("  \"{}\" {}{}{}", c.name, c.ty, if c.nullable { "" } else { " not null" }, c.default.as_ref().map(|d| format!(" default {d}")).unwrap_or_default()))
        .collect();
    lines.extend(constraints.into_iter().flatten().flatten().map(|c| format!("  {c}")));
    let ddl = format!("create table \"{schema}\".\"{name}\" (\n{}\n);", lines.join(",\n"));
    Ok(TableInfo { columns, indexes, foreign_keys, ddl })
}
