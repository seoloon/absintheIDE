//! Databases for the windows (`src-tauri/src/db.rs`, conception phase 5 §3): the saved connections (a file in
//! `<données>/db/`, never a password), the open ones (closed after 10 minutes without use), the consoles' text, the
//! statements run with their results streamed, Redis, the test databases of Docker and the project's `.env`. Nothing
//! here connects before a window asks.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_db::detect::Suggestion;
use absinthe_db::driver::{DbSession, Node, TableInfo};
use absinthe_db::history::{Entry, History};
use absinthe_db::policy::{gate, Gate};
use absinthe_db::profile::{self, Engine, Profile};
use absinthe_db::redis_kv::{RedisSession, RedisValue, Resp};
use absinthe_db::result::{Cell, Column, QueryState, Row};
use absinthe_db::sql::{self, StmtKind};
use absinthe_db::{mysql, postgres, sqlite, Dialect};
use absinthe_docker::provision::{self as prov, DbEngine};
use absinthe_i18n::tr;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde::{Deserialize, Serialize};

use super::{Project, Shell};

const IDLE: Duration = Duration::from_secs(600);
const FIRST_PAGE: usize = 500;
pub const PAGE: usize = 5_000;
/// The most rows one `more` can ask for.
const ALL_CAP: usize = 2_000_000;

#[derive(Clone)]
enum Opened {
    Sql(Arc<dyn DbSession>),
    Redis(Arc<tokio::sync::Mutex<RedisSession>>),
}

struct Live {
    opened: Opened,
    last: Instant,
}

#[derive(Default)]
pub(super) struct Dbs {
    open: tokio::sync::Mutex<HashMap<String, Live>>,
    /// Serialises the read-modify-write of the connections file.
    file: Mutex<()>,
    reaper: AtomicBool,
    listeners: Mutex<Vec<UnboundedSender<()>>>,
}

/// What the explorer lists (`db_list`).
#[derive(Clone, Default, PartialEq)]
pub struct DbList {
    pub profiles: Vec<Profile>,
    /// Connections open now (the explorer's status dots).
    pub connected: Vec<String>,
    /// Connections whose password is known (never the password).
    pub with_secret: Vec<String>,
}

/// What a statement shows while it runs (the `dbQuery` event of the Tauri app).
pub enum Update {
    Statement { index: usize, sql: String },
    Columns { index: usize, columns: Vec<Column> },
    Rows { index: usize, from: usize, rows: Vec<Row> },
    State { index: usize, state: QueryState },
    Finished,
}

pub enum Cmd {
    More(usize),
    All,
    Cancel,
}

/// A run of a console: its updates, and what drives it (`db_run_control`). Dropping it stops the run.
pub struct Run {
    pub updates: UnboundedReceiver<Update>,
    pub control: RunControl,
}

pub struct RunControl {
    tx: tokio::sync::mpsc::UnboundedSender<Cmd>,
    task: tokio::task::JoinHandle<()>,
}

impl RunControl {
    pub fn send(&self, cmd: Cmd) {
        let cmd = match cmd {
            Cmd::More(n) => Cmd::More(n.clamp(1, ALL_CAP)),
            c => c,
        };
        let _ = self.tx.send(cmd);
    }
}

impl Drop for RunControl {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct ConfirmStmt {
    pub text: String,
    pub reason: String,
    pub production: bool,
    pub connection: String,
}

pub enum RunReply {
    Started(Run),
    Confirm(Vec<ConfirmStmt>),
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleDoc {
    pub connection: Option<String>,
    pub text: String,
}

pub struct EnvDiff {
    pub before: Option<String>,
    pub after: String,
    pub replaced: bool,
    /// Git ignores the file (`None`: not a Git project, or Git is missing).
    pub ignored: Option<bool>,
}

pub enum RedisReply {
    Confirm { reason: String },
    Result(Resp),
}

#[derive(Clone)]
pub struct ProvisionIn {
    pub engine: DbEngine,
    pub version: String,
    pub name: String,
    pub persistent: bool,
}

pub fn dialect(e: Engine) -> Option<Dialect> {
    match e {
        Engine::Postgres => Some(Dialect::Postgres),
        Engine::Mysql => Some(Dialect::MySql),
        Engine::Mariadb => Some(Dialect::MariaDb),
        Engine::Sqlite => Some(Dialect::Sqlite),
        Engine::Redis => None,
    }
}

/// The statement of `text` the byte `cursor` is in, cut by the same rules as a run (strings, comments, `$$…$$` do not
/// end it).
pub fn statement_at(engine: Engine, text: &str, cursor: usize) -> Result<String, String> {
    let d = dialect(engine).ok_or(tr!("rs.app.db.a_redis_connection_does_not"))?;
    let stmts = sql::split(d, text);
    sql::statement_at(&stmts, cursor).map(|s| text[s.range.clone()].to_string()).ok_or_else(|| tr!("rs.app.db.no_statement_here").to_string())
}

/// « Coller une URL »: the form's fields, and the password it carried (for the form's field only).
pub fn parse_url(url: &str) -> Result<(Profile, Option<String>), String> {
    profile::parse_url(url)
}

/// `db_provision_plan`: what « Créer » would make (port, image, volume), worded for the dialog.
pub fn provision_plan(spec: &ProvisionIn) -> Result<String, String> {
    let plan = prov::plan(&spec_of(spec, "apercu"), &port_in_use, "x")?;
    let life = match &plan.volume {
        Some(v) => tr!("rs.app.db.kept_in_the_volume", volume = v.as_str()).to_string(),
        None => tr!("rs.app.db.removed_when_the_project_closes").to_string(),
    };
    Ok(tr!("rs.app.db.plan_summary", image = plan.image.as_str(), port = plan.host_port, life = life.as_str()).to_string())
}

fn spec_of(i: &ProvisionIn, project: &str) -> prov::ProvisionSpec {
    prov::ProvisionSpec { engine: i.engine, version: i.version.trim().to_string(), name: i.name.clone(), persistent: i.persistent, project_hash: project.to_string() }
}

fn port_in_use(p: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", p)).is_err()
}

/// 24 hex characters from the OS-seeded hasher keys. shortcut: not a CSPRNG, enough for a database bound to loopback
/// that lives for a project's session; use `getrandom` if these ever face a network.
fn random_password() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2).map(|_| format!("{:012x}", std::collections::hash_map::RandomState::new().build_hasher().finish() & 0xffff_ffff_ffff)).collect()
}

/// A short fingerprint of a project's folder: what ties a test database to its project.
fn project_hash(root: &Path) -> String {
    absinthe_core::persist::fingerprint(root.to_string_lossy().as_bytes()).chars().take(8).collect()
}

fn new_id(name: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    absinthe_core::persist::fingerprint(format!("{name}{nanos}").as_bytes()).chars().take(12).collect()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_default()
}

/// The SSH tunnels of the open connections, closed with them.
static TUNNELS: std::sync::LazyLock<Mutex<HashMap<String, absinthe_remote::tunnel::Tunnel>>> = std::sync::LazyLock::new(Default::default);

fn default_port(e: Engine) -> u16 {
    match e {
        Engine::Postgres => 5432,
        Engine::Mysql | Engine::Mariadb => 3306,
        Engine::Redis => 6379,
        Engine::Sqlite => 0,
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Opens a connection (the engine's driver); the caller holds no lock.
async fn connect(p: &Profile, password: Option<&str>) -> Result<Opened, String> {
    if let Some(alias) = &p.ssh {
        // Through the SSH host: the database is reached from there, the driver talks to a loopback port.
        let conn = absinthe_remote::host::connection(alias).ok_or_else(|| tr!("rs.app.db.the_ssh_host_is_not", alias = alias.as_str()))?;
        let (host, port) = (p.host.clone().unwrap_or_else(|| "127.0.0.1".into()), p.port.unwrap_or_else(|| default_port(p.engine)));
        let tunnel = absinthe_remote::tunnel::Tunnel::open(conn, absinthe_remote::tunnel::Target::Tcp(host, port)).await.map_err(|e| e.to_string())?;
        let mut local = p.clone();
        local.ssh = None;
        local.host = Some("127.0.0.1".into());
        local.port = Some(tunnel.port);
        // shortcut: the drivers verify the certificate against the address they connect to (127.0.0.1 here), so
        // « vérifier le serveur » cannot hold through a tunnel; refused rather than silently weakened. Add a TLS server
        // name to the profile when a database needs both.
        if local.ssl == profile::SslMode::VerifyFull {
            return Err(tr!("rs.app.db.encrypt_and_verify_the_server").into());
        }
        let opened = Box::pin(connect(&local, password)).await?;
        TUNNELS.lock().unwrap().insert(p.id.clone(), tunnel);
        return Ok(opened);
    }
    match p.engine {
        Engine::Sqlite => {
            let path = p.path.clone().ok_or(tr!("rs.app.db.no_sqlite_file"))?;
            let ro = p.read_only;
            let s = blocking(move || sqlite::open(&path, ro).map_err(|e| e.message)).await?;
            Ok(Opened::Sql(Arc::new(s)))
        }
        Engine::Postgres => Ok(Opened::Sql(Arc::new(postgres::connect(p, password).await.map_err(|e| e.message)?))),
        Engine::Mysql | Engine::Mariadb => Ok(Opened::Sql(Arc::new(mysql::connect(p, password).await.map_err(|e| e.message)?))),
        Engine::Redis => Ok(Opened::Redis(Arc::new(tokio::sync::Mutex::new(absinthe_db::redis_kv::connect(p, password).await.map_err(|e| e.message)?)))),
    }
}

impl Shell {
    fn db_dir(&self) -> PathBuf {
        self.store.data_dir().join("db")
    }

    /// The windows read the list again (`dbChanged`).
    fn db_changed(&self) {
        self.db.listeners.lock().unwrap().retain(|l| l.unbounded_send(()).is_ok());
    }

    async fn db_profiles(&self) -> Result<Vec<Profile>, String> {
        let path = self.db_dir().join("connections.toml");
        blocking(move || profile::load(&path)).await
    }

    async fn db_profile(&self, id: &str) -> Result<Profile, String> {
        self.db_profiles().await?.into_iter().find(|p| p.id == id).ok_or_else(|| tr!("rs.app.db.unknown_connection").to_string())
    }

    /// The saved password of connection `id` (the credential store, read off the async threads).
    async fn db_password(&self, id: &str) -> Result<Option<String>, String> {
        let (store, name) = (self.secrets.clone(), secret_name(id));
        tokio::task::spawn_blocking(move || store.get(&name)).await.map_err(|e| e.to_string())?
    }

    /// Saves (or forgets, with `""`) the password of connection `id` in the credential store; its reference for the file.
    async fn db_set_password(&self, id: &str, password: &str) -> Result<Option<String>, String> {
        let (store, name, pw) = (self.secrets.clone(), secret_name(id), password.to_string());
        tokio::task::spawn_blocking(move || if pw.is_empty() { store.delete(&name).map(|()| None) } else { store.set(&name, &pw).map(|()| Some(name)) }).await.map_err(|e| e.to_string())?
    }

    /// The open connection `id`, opened now if it was not.
    async fn db_session(&self, id: &str) -> Result<Opened, String> {
        if let Some(l) = self.db.open.lock().await.get_mut(id) {
            l.last = Instant::now();
            return Ok(l.opened.clone());
        }
        let p = self.db_profile(id).await?;
        let pw = self.db_password(id).await?;
        let opened = connect(&p, pw.as_deref()).await?;
        self.db.open.lock().await.insert(id.to_string(), Live { opened: opened.clone(), last: Instant::now() });
        self.db_changed();
        Ok(opened)
    }

    async fn db_sql(&self, id: &str) -> Result<Arc<dyn DbSession>, String> {
        match self.db_session(id).await? {
            Opened::Sql(s) => Ok(s),
            Opened::Redis(_) => Err(tr!("rs.app.db.a_redis_connection_has_no").into()),
        }
    }

    async fn db_redis(&self, id: &str) -> Result<Arc<tokio::sync::Mutex<RedisSession>>, String> {
        match self.db_session(id).await? {
            Opened::Redis(r) => Ok(r),
            Opened::Sql(_) => Err(tr!("rs.app.db.not_a_redis_connection").into()),
        }
    }

    /// The connections file without the ones in `ids`, their passwords and open sessions forgotten.
    async fn db_forget(&self, ids: &[String]) -> Result<(), String> {
        let path = self.db_dir().join("connections.toml");
        {
            let _guard = self.db.file.lock().map_err(|e| e.to_string())?;
            let mut all = profile::load(&path)?;
            all.retain(|p| !ids.contains(&p.id));
            profile::save(&path, &all)?;
        }
        let mut open = self.db.open.lock().await;
        for id in ids {
            open.remove(id);
        }
        drop(open);
        for id in ids {
            self.db_set_password(id, "").await?;
        }
        self.db_changed();
        Ok(())
    }

    /// Closes the connections unused for 10 minutes (once started, for the app's life).
    fn db_reap(self: &Arc<Self>) {
        if self.db.reaper.swap(true, Ordering::Relaxed) {
            return;
        }
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(shell) = weak.upgrade() else { return };
                let closed = {
                    let mut open = shell.db.open.lock().await;
                    let before = open.len();
                    open.retain(|_, l| l.last.elapsed() < IDLE);
                    TUNNELS.lock().unwrap().retain(|id, _| open.contains_key(id));
                    before != open.len()
                };
                if closed {
                    shell.db_changed();
                }
            }
        });
    }
}

impl Project {
    /// Runs `f` on the core's runtime.
    fn db_task<T, F>(&self, f: F) -> impl std::future::Future<Output = Result<T, String>> + use<T, F>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T, String>> + Send + 'static,
    {
        let done = self.shell.spawn(f);
        async move { done.await.unwrap_or_else(|| Err(tr!("redisConsole.cancelled").into())) }
    }

    /// Each change of the connections (saved, removed, opened, closed): the windows read the list again.
    pub fn db_changes(&self) -> UnboundedReceiver<()> {
        let (tx, rx) = unbounded();
        self.shell.db.listeners.lock().unwrap().push(tx);
        rx
    }

    pub fn db_list(&self) -> impl std::future::Future<Output = Result<DbList, String>> + use<> {
        let shell = self.shell.clone();
        shell.db_reap();
        self.db_task(async move {
            let profiles = shell.db_profiles().await?;
            let connected = shell.db.open.lock().await.keys().cloned().collect();
            let with_secret = profiles.iter().filter(|p| p.secret.is_some()).map(|p| p.id.clone()).collect();
            Ok(DbList { profiles, connected, with_secret })
        })
    }

    /// Adds or replaces a connection. `password`: `Some("")` forgets it, `None` keeps the one known.
    pub fn db_save(&self, mut profile: Profile, password: Option<String>) -> impl std::future::Future<Output = Result<Profile, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            if profile.name.trim().is_empty() {
                return Err(tr!("rs.app.db.the_connection_has_no_name").into());
            }
            if profile.id.is_empty() {
                profile.id = new_id(&profile.name);
            }
            if !profile.id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
                return Err(tr!("rs.app.db.connection_identifier_refused").into());
            }
            if let Some(pw) = password {
                profile.secret = shell.db_set_password(&profile.id, &pw).await?;
            }
            let path = shell.db_dir().join("connections.toml");
            {
                let _guard = shell.db.file.lock().map_err(|e| e.to_string())?;
                let mut all = profile::load(&path)?;
                match all.iter_mut().find(|p| p.id == profile.id) {
                    Some(slot) => *slot = profile.clone(),
                    None => all.push(profile.clone()),
                }
                profile::save(&path, &all)?;
            }
            // A changed connection is opened again on the next use.
            shell.db.open.lock().await.remove(&profile.id);
            TUNNELS.lock().unwrap().remove(&profile.id);
            shell.db_changed();
            Ok(profile)
        })
    }

    pub fn db_delete(&self, id: String) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move { shell.db_forget(&[id]).await })
    }

    /// « Tester »: connects with this form (the known password when none is typed), asks `select 1`, disconnects.
    pub fn db_test(&self, profile: Profile, password: Option<String>) -> impl std::future::Future<Output = Result<String, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            let pw = match password.filter(|p| !p.is_empty()) {
                Some(pw) => Some(pw),
                None => shell.db_password(&profile.id).await?,
            };
            let started = Instant::now();
            match connect(&profile, pw.as_deref()).await? {
                Opened::Sql(s) => {
                    let mut q = s.execute("select 1").await.map_err(|e| e.message)?;
                    q.all(1).await;
                    if let QueryState::Failed { message, .. } = &q.state {
                        return Err(message.clone());
                    }
                }
                Opened::Redis(r) => {
                    r.lock().await.command(&["PING".to_string()]).await.map_err(|e| e.message)?;
                }
            }
            Ok(tr!("rs.app.db.connection_succeeded_ms", a0 = started.elapsed().as_millis()).to_string())
        })
    }

    /// What lies under `path` (`[]`: the top of the connection), for the explorer's lazy tree.
    pub fn db_children(&self, id: String, path: Vec<String>) -> impl std::future::Future<Output = Result<Vec<Node>, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move { shell.db_sql(&id).await?.children(&path).await.map_err(|e| e.message) })
    }

    pub fn db_table(&self, id: String, path: Vec<String>) -> impl std::future::Future<Output = Result<TableInfo, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move { shell.db_sql(&id).await?.table(&path).await.map_err(|e| e.message) })
    }

    pub fn db_close(&self, id: String) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            shell.db.open.lock().await.remove(&id);
            TUNNELS.lock().unwrap().remove(&id);
            shell.db_changed();
            Ok(())
        })
    }

    /// The project's suggestions (`.env*`, Compose services of known images, SQLite files), without any connection.
    pub fn db_detect(&self) -> impl std::future::Future<Output = Result<Vec<Suggestion>, String>> + use<> {
        let root = self.root.clone();
        self.db_task(blocking(move || {
            let compose = absinthe_project::detect::compose::FILES.iter().find_map(|f| std::fs::read_to_string(root.join(f)).ok().map(|t| (f.to_string(), t)));
            let services: Vec<(String, Option<String>)> = compose.as_ref().map(|(_, t)| absinthe_project::detect::compose::services(t).into_iter().map(|s| (s.name, s.image)).collect()).unwrap_or_default();
            Ok(absinthe_db::detect::detect(&root, compose.as_ref().map(|(f, _)| (f.as_str(), services.as_slice()))))
        }))
    }

    /// Tables and their columns, for the editor's completion.
    pub fn db_schema(&self, id: String) -> impl std::future::Future<Output = Result<BTreeMap<String, Vec<String>>, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            let p = shell.db_profile(&id).await?;
            let sql = match p.engine {
                Engine::Postgres => "select table_name::text, column_name::text from information_schema.columns where table_schema not in ('pg_catalog','information_schema') order by table_name, ordinal_position",
                Engine::Mysql | Engine::Mariadb => "select table_name, column_name from information_schema.columns where table_schema = database() order by table_name, ordinal_position",
                Engine::Sqlite => "select m.name, p.name from sqlite_master m, pragma_table_info(m.name) p where m.type in ('table','view') order by m.name, p.cid",
                Engine::Redis => return Ok(BTreeMap::new()),
            };
            let mut q = shell.db_sql(&id).await?.execute(sql).await.map_err(|e| e.message)?;
            q.all(200_000).await;
            if let QueryState::Failed { message, .. } = &q.state {
                return Err(message.clone());
            }
            let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for row in &q.rows {
                if let [Cell::Text { text: t }, Cell::Text { text: c }] = row.as_slice() {
                    out.entry(t.clone()).or_default().push(c.clone());
                }
            }
            Ok(out)
        })
    }

    /// Runs `sql` (one or several statements) on `connection`. Each statement is classified first: a read-only
    /// connection refuses writes here, and what needs a confirmation comes back as `Confirm` (nothing is sent) until
    /// asked again with `confirmed`. A long result stays paused after its first rows until the console asks for more.
    pub fn db_run(&self, connection: String, sql: String, confirmed: bool) -> impl std::future::Future<Output = Result<RunReply, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            let p = shell.db_profile(&connection).await?;
            let d = dialect(p.engine).ok_or(tr!("rs.app.db.a_redis_connection_does_not"))?;
            let stmts: Vec<String> = sql::split(d, &sql).into_iter().map(|s| sql[s.range].to_string()).collect();
            if stmts.is_empty() {
                return Err(tr!("rs.app.db.nothing_to_run").into());
            }
            let mut ask = Vec::new();
            for text in &stmts {
                match gate(&p, &sql::classify(d, text)) {
                    Gate::Run => {}
                    Gate::Refuse { message } => return Err(message),
                    Gate::Confirm { reason, production } => ask.push(ConfirmStmt { text: text.clone(), reason, production, connection: p.name.clone() }),
                }
            }
            if !ask.is_empty() && !confirmed {
                return Ok(RunReply::Confirm(ask));
            }
            let session = shell.db_sql(&connection).await?;
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let (out, updates) = unbounded();
            let history = shell.db_dir().join("history.sqlite");
            let task = tokio::spawn(async move {
                let emit = |u: Update| drop(out.unbounded_send(u));
                'script: for (index, text) in stmts.into_iter().enumerate() {
                    emit(Update::Statement { index, sql: text.clone() });
                    let mut q = match session.execute(&text).await {
                        Ok(q) => q,
                        Err(e) => {
                            emit(Update::State { index, state: QueryState::Failed { message: e.message, position: e.position } });
                            break;
                        }
                    };
                    let (mut sent, mut columns_sent, mut want, mut all) = (0, false, FIRST_PAGE, false);
                    loop {
                        let before = q.rows.len();
                        tokio::select! {
                            () = q.more(want) => {}
                            Some(Cmd::Cancel) = rx.recv() => q.cancel(),
                        }
                        if !columns_sent && !q.columns.is_empty() {
                            columns_sent = true;
                            emit(Update::Columns { index, columns: q.columns.clone() });
                        }
                        if q.rows.len() > sent {
                            emit(Update::Rows { index, from: sent, rows: q.rows[sent..].to_vec() });
                            sent = q.rows.len();
                        }
                        emit(Update::State { index, state: q.state.clone() });
                        if !matches!(q.state, QueryState::Paused { .. }) {
                            break;
                        }
                        // « Tout charger »: page after page, until the result ends, the memory cap stops it (no
                        // progress) or the user cancels.
                        if all && q.rows.len() > before {
                            continue;
                        }
                        all = false;
                        // Paused: nothing is read until the console asks.
                        match rx.recv().await {
                            Some(Cmd::More(n)) => want = n,
                            Some(Cmd::All) => (want, all) = (PAGE, true),
                            Some(Cmd::Cancel) | None => {
                                q.cancel();
                                emit(Update::State { index, state: QueryState::Cancelled });
                                break;
                            }
                        }
                    }
                    let (status, ms, rows) = match &q.state {
                        QueryState::Done { rows, duration_ms, .. } => ("ok", *duration_ms, Some(*rows as u64)),
                        QueryState::Failed { .. } => ("erreur", 0, None),
                        _ => ("annulée", 0, Some(q.rows.len() as u64)),
                    };
                    let failed = matches!(q.state, QueryState::Failed { .. });
                    drop(q);
                    let entry = Entry { stmt: text, at: now(), duration_ms: ms, rows, status: status.into() };
                    let (history, connection) = (history.clone(), connection.clone());
                    let _ = tokio::task::spawn_blocking(move || History::open(&history).and_then(|h| h.record(&connection, d, &entry))).await;
                    if failed {
                        break 'script;
                    }
                }
                emit(Update::Finished);
            });
            Ok(RunReply::Started(Run { updates, control: RunControl { tx, task } }))
        })
    }

    pub fn db_history(&self, connection: String, filter: String) -> impl std::future::Future<Output = Result<Vec<Entry>, String>> + use<> {
        let path = self.shell.db_dir().join("history.sqlite");
        self.db_task(blocking(move || History::open(&path).and_then(|h| h.search(&connection, &filter, 200)).map_err(|e| e.to_string())))
    }

    /// Runs a read-only statement again and writes everything it returns to `path`.
    pub fn db_export(&self, connection: String, sql: String, format: absinthe_db::export::Format, path: PathBuf) -> impl std::future::Future<Output = Result<u64, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            let p = shell.db_profile(&connection).await?;
            let d = dialect(p.engine).ok_or(tr!("rs.app.db.a_redis_connection_does_not"))?;
            if !matches!(sql::classify(d, &sql), StmtKind::Read) {
                return Err(tr!("rs.app.db.only_a_read_can_be_exported").into());
            }
            let mut q = shell.db_sql(&connection).await?.execute(&sql).await.map_err(|e| e.message)?;
            q.all(usize::MAX).await;
            if let QueryState::Failed { message, .. } = &q.state {
                return Err(message.clone());
            }
            let (columns, rows) = (q.columns.clone(), std::mem::take(&mut q.rows));
            let n = rows.len() as u64;
            blocking(move || {
                let mut out = std::io::BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
                let null = if matches!(format, absinthe_db::export::Format::Csv) { "" } else { "NULL" };
                absinthe_db::export::write(&columns, &rows, format, null, &mut out).map_err(|e| e.to_string())?;
                std::io::Write::flush(&mut out).map_err(|e| e.to_string())
            })
            .await?;
            Ok(n)
        })
    }

    fn console_file(&self, id: &str) -> Result<PathBuf, String> {
        let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        ok.then(|| self.shell.db_dir().join("consoles").join(format!("{id}.json"))).ok_or_else(|| tr!("rs.app.db.console_identifier_refused").to_string())
    }

    /// A new console's file (`db_console_open`): its id.
    pub fn db_console_new(&self, connection: Option<String>, text: String) -> Result<String, String> {
        let id = new_id("console");
        self.db_console_save(&id, connection, text)?;
        Ok(id)
    }

    pub fn db_console_load(&self, id: &str) -> Result<ConsoleDoc, String> {
        match std::fs::read(self.console_file(id)?) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ConsoleDoc::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn db_console_save(&self, id: &str, connection: Option<String>, text: String) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&ConsoleDoc { connection, text }).map_err(|e| e.to_string())?;
        absinthe_core::persist::write_atomic_sync(&self.console_file(id)?, &bytes).map_err(|e| e.to_string())
    }

    /// `scheme://user:password@host:port/database`: what a project's code connects with.
    pub fn db_connection_url(&self, id: String) -> impl std::future::Future<Output = Result<String, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move {
            let p = shell.db_profile(&id).await?;
            let pw = shell.db_password(&id).await?;
            Ok(connection_url(&p, pw.as_deref()))
        })
    }

    /// A bare file name in the project's root: never a path out of it.
    fn env_path(&self, file: &str) -> Result<PathBuf, String> {
        if file.is_empty() || file.contains(['/', '\\']) || file.starts_with("..") {
            return Err(tr!("rs.app.db.file_refused", file = format!("{file:?}")).to_string());
        }
        Ok(self.root.join(file))
    }

    pub fn env_preview(&self, file: String, variable: String, value: String) -> impl std::future::Future<Output = Result<EnvDiff, String>> + use<> {
        let (path, root) = (self.env_path(&file), self.root.clone());
        self.db_task(blocking(move || {
            let path = path?;
            let before = read_env(&path)?;
            let edit = absinthe_db::envfile::set(before.as_deref(), &variable, &value)?;
            let ignored = absinthe_project::detect::which("git").and_then(|git| {
                let mut c = std::process::Command::new(git);
                #[cfg(windows)]
                std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
                match c.args(["check-ignore", "-q", &file]).current_dir(&root).output().ok()?.status.code()? {
                    0 => Some(true),
                    1 => Some(false),
                    _ => None,
                }
            });
            Ok(EnvDiff { before, after: edit.after, replaced: edit.replaced, ignored })
        }))
    }

    pub fn env_apply(&self, file: String, variable: String, value: String) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let (path, written) = (self.env_path(&file), self.shell.written.clone());
        self.db_task(blocking(move || {
            let path = path?;
            let edit = absinthe_db::envfile::set(read_env(&path)?.as_deref(), &variable, &value)?;
            written.record(&path);
            std::fs::write(&path, edit.after).map_err(|e| e.to_string())
        }))
    }

    pub fn redis_scan(&self, id: String, pattern: String, cursor: u64, count: usize) -> impl std::future::Future<Output = Result<(u64, Vec<String>), String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move { shell.db_redis(&id).await?.lock().await.scan(&pattern, cursor, count.clamp(1, 1000)).await.map_err(|e| e.message) })
    }

    pub fn redis_value(&self, id: String, key: String) -> impl std::future::Future<Output = Result<RedisValue, String>> + use<> {
        let shell = self.shell.clone();
        self.db_task(async move { shell.db_redis(&id).await?.lock().await.value(&key).await.map_err(|e| e.message) })
    }

    /// A typed command line: what `classify` calls destructive is sent back as a question first.
    pub fn redis_command(&self, id: String, line: String, confirmed: bool) -> impl std::future::Future<Output = Result<RedisReply, String>> + use<> {
        use absinthe_db::redis_kv::{classify, split_args, Class};
        let shell = self.shell.clone();
        self.db_task(async move {
            let argv = split_args(&line)?;
            if let (Class::Destructive { reason }, false) = (classify(&argv), confirmed) {
                return Ok(RedisReply::Confirm { reason });
            }
            let resp = shell.db_redis(&id).await?.lock().await.command(&argv).await.map_err(|e| e.message)?;
            Ok(RedisReply::Result(resp))
        })
    }

    /// « Créer une base de test »: a container on this machine's Docker (a free port on 127.0.0.1, a random password
    /// kept for the session), waited for, then added as a connection. `progress` gets each step.
    // shortcut: this machine's engine only (a connected SSH host's Docker comes with the SSH connections).
    pub fn db_provision(&self, spec: ProvisionIn, progress: UnboundedSender<String>) -> impl std::future::Future<Output = Result<Profile, String>> + use<> {
        let (shell, project) = (self.shell.clone(), project_hash(&self.root));
        self.db_task(async move {
            let spec = spec_of(&spec, &project);
            let engine = docker().await?;
            let pw = random_password();
            let plan = prov::plan(&spec, &port_in_use, &pw)?;
            let step = |s: String| drop(progress.unbounded_send(s));
            step(tr!("rs.app.db.creating_the_container", name = plan.container_name.as_str()).to_string());
            let container = engine.provision(&plan, &step).await.map_err(|e| e.to_string())?;
            let kind = match spec.engine {
                DbEngine::Postgres => Engine::Postgres,
                DbEngine::MySql => Engine::Mysql,
                DbEngine::MariaDb => Engine::Mariadb,
                DbEngine::Redis => Engine::Redis,
            };
            let mut p = Profile::new(&new_id(&spec.name), spec.name.trim(), kind);
            (p.host, p.port, p.user, p.database) = (Some("127.0.0.1".into()), Some(plan.host_port), plan.user.clone(), plan.database.clone());
            (p.ssl, p.container, p.temporary, p.project) = (profile::SslMode::Disable, Some(container.clone()), !spec.persistent, Some(project));
            // The server needs a moment (an image's first start initialises its data): wait for a real connection.
            step(tr!("rs.app.db.waiting_for_the_server").to_string());
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                match connect(&p, Some(&pw)).await {
                    Ok(_) => break,
                    Err(e) if Instant::now() >= deadline => {
                        let _ = engine.remove_now(&container, true).await;
                        return Err(tr!("rs.app.db.the_server_did_not_answer", e = e.as_str()).to_string());
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                }
            }
            p.secret = shell.db_set_password(&p.id, &pw).await?;
            let path = shell.db_dir().join("connections.toml");
            {
                let _guard = shell.db.file.lock().map_err(|e| e.to_string())?;
                let mut all = profile::load(&path)?;
                all.push(p.clone());
                profile::save(&path, &all)?;
            }
            shell.db_changed();
            Ok(p)
        })
    }

    /// The project closed: its temporary test databases and their connections go (in the background). Docker not
    /// answering leaves them.
    // shortcut: the leftovers of a crash are not swept at the next start, and quitting otherwise than for an update leaves
    // them (the Tauri app's `remove_temporary(None)` at quit); call `db_forget_temporary(None)` from a quit hook.
    pub fn db_remove_temporary(&self) {
        let (shell, hash) = (self.shell.clone(), project_hash(&self.root));
        drop(self.shell.spawn(async move { shell.db_forget_temporary(Some(hash)).await }));
    }
}

impl Shell {
    /// The temporary test databases, as the close confirmation names them.
    pub(super) async fn db_temporary_names(&self) -> Vec<String> {
        self.db_profiles().await.unwrap_or_default().into_iter().filter(|p| p.temporary).map(|p| tr!("rs.app.db.test_database", name = p.name)).collect()
    }

    /// Removes the temporary test databases of the project `hash` (`None`: all of them), and their connections.
    pub(super) async fn db_forget_temporary(&self, hash: Option<String>) {
        let Ok(all) = self.db_profiles().await else { return };
        let mine: Vec<Profile> = all.into_iter().filter(|p| p.temporary && (hash.is_none() || p.project == hash)).collect();
        if mine.is_empty() {
            return;
        }
        let Ok(engine) = docker().await else { return };
        let mut gone = Vec::new();
        for p in mine {
            if let Some(c) = &p.container
                && engine.remove_now(c, true).await.is_err()
            {
                continue;
            }
            gone.push(p.id);
        }
        let _ = self.db_forget(&gone).await;
    }
}

/// This machine's Docker engine, when it runs.
async fn docker() -> Result<absinthe_docker::Engine, String> {
    use absinthe_docker::detect::{detect, DetectEnv, Os};
    let env = DetectEnv {
        docker_host: std::env::var("DOCKER_HOST").ok(),
        cli: absinthe_project::detect::which("docker"),
        home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into).unwrap_or_default(),
        os: Os::current(),
    };
    match detect(&env).await {
        absinthe_docker::DockerState::Running { endpoint, .. } | absinthe_docker::DockerState::CliMissing { endpoint } => absinthe_docker::Engine::connect(&endpoint).map_err(|e| e.to_string()),
        _ => Err(tr!("rs.app.db.docker_is_not_running").into()),
    }
}

fn read_env(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn connection_url(p: &Profile, pw: Option<&str>) -> String {
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let scheme = match p.engine {
        Engine::Postgres => "postgresql",
        Engine::Mysql | Engine::Mariadb => "mysql",
        Engine::Redis => "redis",
        Engine::Sqlite => return format!("sqlite://{}", p.path.as_ref().map(|x| x.display().to_string()).unwrap_or_default()),
    };
    let auth = match (&p.user, pw) {
        (Some(u), Some(w)) => format!("{}:{}@", enc(u), enc(w)),
        (None, Some(w)) => format!(":{}@", enc(w)),
        (Some(u), None) => format!("{}@", enc(u)),
        _ => String::new(),
    };
    let db = p.database.clone().or_else(|| p.redis_db.map(|n| n.to_string())).map(|d| format!("/{d}")).unwrap_or_default();
    format!("{scheme}://{auth}{}:{}{db}", p.host.as_deref().unwrap_or("127.0.0.1"), p.port.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::{connection_url, statement_at};
    use absinthe_db::profile::{Engine, Profile};

    #[test]
    fn statement_under_the_cursor_and_url() {
        let text = "select 1;\nselect 'a;b' from t;";
        assert_eq!(statement_at(Engine::Sqlite, text, 12).unwrap(), "select 'a;b' from t");
        assert!(statement_at(Engine::Redis, text, 0).is_err());
        let mut p = Profile::new("a", "a", Engine::Postgres);
        (p.host, p.port, p.user, p.database) = (Some("h".into()), Some(5432), Some("u".into()), Some("d".into()));
        assert_eq!(connection_url(&p, Some("p@ss")), "postgresql://u:p%40ss@h:5432/d");
    }
}

/// The credential store's name of a connection's password (as the Tauri app names it).
pub fn secret_name(id: &str) -> String {
    format!("db/{id}")
}
