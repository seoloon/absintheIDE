//! « Bases de données » (conception phase 5 §3): the core keeps the saved connections (a file in `<données>/db/`,
//! never a password: that is in the keychain under `db/<id>`), opens a connection when a window asks, and closes it
//! after 10 minutes without use. Nothing here connects at startup.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::WindowId;
use absinthe_db::detect::{self, Suggestion};
use absinthe_db::driver::{DbSession, Node, TableInfo};
use absinthe_db::policy::{gate, Gate};
use absinthe_db::profile::{self, Engine, Profile};
use absinthe_db::redis_kv::RedisSession;
use absinthe_db::sql::{self, StmtKind};
use absinthe_db::{mysql, postgres, sqlite, Dialect};
use serde::Serialize;
use tauri::State;

use crate::secrets::Secrets;
use crate::state::Core;

const IDLE: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub enum Opened {
    Sql(Arc<dyn DbSession>),
    Redis(Arc<tokio::sync::Mutex<RedisSession>>),
}

struct Live {
    opened: Opened,
    last: Instant,
}

#[derive(Default)]
pub struct Dbs {
    open: tokio::sync::Mutex<HashMap<String, Live>>,
    /// Serialises the read-modify-write of the connections file.
    file: Mutex<()>,
    reaper: std::sync::atomic::AtomicBool,
    /// The statement each console runs (or holds paused).
    runs: Mutex<HashMap<String, Run>>,
}

pub fn secret_name(id: &str) -> String {
    format!("db/{id}")
}

fn file(core: &Core) -> PathBuf {
    core.store.data_dir().join("db").join("connections.toml")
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

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

async fn password(secrets: &Arc<Secrets>, p: &Profile) -> Result<Option<String>, String> {
    let (s, name) = (secrets.clone(), p.secret.clone());
    match name {
        Some(n) => blocking(move || s.get(&n)).await,
        None => Ok(None),
    }
}

/// Opens a connection (the engine's driver); the caller holds no lock.
pub async fn connect(p: &Profile, password: Option<&str>) -> Result<Opened, String> {
    if p.ssh.is_some() {
        return Err("la connexion passe par un tunnel SSH : disponible avec le développement distant".into());
    }
    let sql = |s: Arc<dyn DbSession>| Opened::Sql(s);
    match p.engine {
        Engine::Sqlite => {
            let path = p.path.clone().ok_or("aucun fichier SQLite")?;
            let ro = p.read_only;
            let s = blocking(move || sqlite::open(&path, ro).map_err(|e| e.message)).await?;
            Ok(sql(Arc::new(s)))
        }
        Engine::Postgres => Ok(sql(Arc::new(postgres::connect(p, password).await.map_err(|e| e.message)?))),
        Engine::Mysql | Engine::Mariadb => Ok(sql(Arc::new(mysql::connect(p, password).await.map_err(|e| e.message)?))),
        Engine::Redis => Ok(Opened::Redis(Arc::new(tokio::sync::Mutex::new(absinthe_db::redis_kv::connect(p, password).await.map_err(|e| e.message)?)))),
    }
}

/// The open connection `id`, opened now if it was not (the keychain asked off the async threads).
pub async fn session(core: &Core, secrets: &Arc<Secrets>, id: &str) -> Result<Opened, String> {
    if let Some(l) = core.db.open.lock().await.get_mut(id) {
        l.last = Instant::now();
        return Ok(l.opened.clone());
    }
    let p = list_profiles(core).await?.into_iter().find(|p| p.id == id).ok_or("connexion inconnue")?;
    let pw = password(secrets, &p).await?;
    let opened = connect(&p, pw.as_deref()).await?;
    core.db.open.lock().await.insert(id.to_string(), Live { opened: opened.clone(), last: Instant::now() });
    core.sink.to_all(CoreEvent::DbChanged);
    Ok(opened)
}

pub async fn list_profiles(core: &Core) -> Result<Vec<Profile>, String> {
    let path = file(core);
    blocking(move || profile::load(&path)).await
}

fn reap(app: tauri::AppHandle) {
    use tauri::Manager;
    let core = app.state::<Core>();
    if core.db.reaper.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let core = app.state::<Core>();
            let closed = {
                let mut open = core.db.open.lock().await;
                let before = open.len();
                open.retain(|_, l| l.last.elapsed() < IDLE);
                before != open.len()
            };
            if closed {
                core.sink.to_all(CoreEvent::DbChanged);
            }
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbList {
    profiles: Vec<Profile>,
    /// Connections open now (the explorer's status dots).
    connected: Vec<String>,
    /// Connections whose password is in the keychain (never the password).
    with_secret: Vec<String>,
}

#[tauri::command]
pub async fn db_list(app: tauri::AppHandle, core: State<'_, Core>) -> Result<DbList, String> {
    reap(app);
    let profiles = list_profiles(&core).await?;
    let connected = core.db.open.lock().await.keys().cloned().collect();
    let with_secret = profiles.iter().filter(|p| p.secret.is_some()).map(|p| p.id.clone()).collect();
    Ok(DbList { profiles, connected, with_secret })
}

fn new_id(name: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    absinthe_core::persist::fingerprint(format!("{name}{nanos}").as_bytes()).chars().take(12).collect()
}

/// Adds or replaces a connection. `password`: sent once, to the keychain (`Some("")` forgets it); `None` keeps the
/// one that is there. The file never holds it.
#[tauri::command]
pub async fn db_save(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, mut profile: Profile, password: Option<String>) -> Result<Profile, String> {
    if profile.name.trim().is_empty() {
        return Err("la connexion n'a pas de nom".into());
    }
    if profile.id.is_empty() {
        profile.id = new_id(&profile.name);
    }
    if !profile.id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
        return Err("identifiant de connexion refusé".into());
    }
    let profile = store_profile(&file(&core), &core.db.file, secrets.inner(), profile, password).await?;
    // A changed connection is opened again on the next use.
    core.db.open.lock().await.remove(&profile.id);
    core.sink.to_all(CoreEvent::DbChanged);
    Ok(profile)
}

/// The password to the keychain, the rest to the file (`password`: `None` keeps the one there, `Some("")` forgets it).
async fn store_profile(path: &std::path::Path, lock: &Mutex<()>, secrets: &Arc<Secrets>, mut profile: Profile, password: Option<String>) -> Result<Profile, String> {
    let (s, name) = (secrets.clone(), secret_name(&profile.id));
    match password.as_deref() {
        Some("") => {
            let s2 = s.clone();
            blocking(move || s2.delete(&name)).await?;
            profile.secret = None;
        }
        Some(pw) => {
            let pw = pw.to_string();
            blocking(move || s.set(&name, &pw)).await?;
            profile.secret = Some(secret_name(&profile.id));
        }
        None => {}
    }
    let guard = lock.lock().map_err(|e| e.to_string())?;
    let mut all = profile::load(path)?;
    match all.iter_mut().find(|p| p.id == profile.id) {
        Some(slot) => *slot = profile.clone(),
        None => all.push(profile.clone()),
    }
    profile::save(path, &all)?;
    drop(guard);
    Ok(profile)
}

#[tauri::command]
pub async fn db_delete(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, id: String) -> Result<(), String> {
    core.db.open.lock().await.remove(&id);
    let (s, name) = (secrets.inner().clone(), secret_name(&id));
    blocking(move || s.delete(&name)).await?;
    let path = file(&core);
    let _guard = core.db.file.lock().map_err(|e| e.to_string())?;
    let mut all = profile::load(&path)?;
    all.retain(|p| p.id != id);
    profile::save(&path, &all)?;
    drop(_guard);
    core.sink.to_all(CoreEvent::DbChanged);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parsed {
    profile: Profile,
    /// What the user pasted carried a password: it comes back for the form's password field (typed by the user in the
    /// same dialog), and the address itself is kept nowhere.
    password: Option<String>,
}

/// « Coller une URL ».
#[tauri::command]
pub fn db_parse_url(url: String) -> Result<Parsed, String> {
    let (profile, password) = profile::parse_url(&url)?;
    Ok(Parsed { profile, password })
}

/// « Tester »: connects with this form (the saved password when none is typed), asks `select 1`, disconnects.
#[tauri::command]
pub async fn db_test(secrets: State<'_, Arc<Secrets>>, profile: Profile, password: Option<String>) -> Result<String, String> {
    let pw = match password {
        Some(p) if !p.is_empty() => Some(p),
        _ => password_of(secrets.inner(), &profile).await?,
    };
    let started = Instant::now();
    match connect(&profile, pw.as_deref()).await? {
        Opened::Sql(s) => {
            let mut q = s.execute("select 1").await.map_err(|e| e.message)?;
            q.all(1).await;
            if let absinthe_db::result::QueryState::Failed { message, .. } = &q.state {
                return Err(message.clone());
            }
        }
        Opened::Redis(r) => {
            r.lock().await.command(&["PING".to_string()]).await.map_err(|e| e.message)?;
        }
    }
    Ok(format!("Connexion réussie ({} ms)", started.elapsed().as_millis()))
}

async fn password_of(secrets: &Arc<Secrets>, p: &Profile) -> Result<Option<String>, String> {
    let name = if p.id.is_empty() { None } else { Some(secret_name(&p.id)) };
    let s = secrets.clone();
    match name {
        Some(n) => blocking(move || s.get(&n)).await,
        None => Ok(None),
    }
}

async fn sql_session(core: &Core, secrets: &Arc<Secrets>, id: &str) -> Result<Arc<dyn DbSession>, String> {
    match session(core, secrets, id).await? {
        Opened::Sql(s) => Ok(s),
        Opened::Redis(_) => Err("une connexion Redis n'a pas de tables : utilisez le navigateur de clés".into()),
    }
}

/// What lies under `path` (`[]`: the top of the connection), for the explorer's lazy tree.
#[tauri::command]
pub async fn db_children(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, id: String, path: Vec<String>) -> Result<Vec<Node>, String> {
    sql_session(&core, secrets.inner(), &id).await?.children(&path).await.map_err(|e| e.message)
}

#[tauri::command]
pub async fn db_table(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, id: String, path: Vec<String>) -> Result<TableInfo, String> {
    sql_session(&core, secrets.inner(), &id).await?.table(&path).await.map_err(|e| e.message)
}

#[tauri::command]
pub async fn db_close(core: State<'_, Core>, id: String) -> Result<(), String> {
    core.db.open.lock().await.remove(&id);
    core.sink.to_all(CoreEvent::DbChanged);
    Ok(())
}

/// The project's suggestions (`.env*`, Compose services of known images, SQLite files), without any connection.
#[tauri::command]
pub async fn db_detect(core: State<'_, Core>, window: WindowId) -> Result<Vec<Suggestion>, String> {
    let (_, root) = crate::project::project(&core, &window)?;
    blocking(move || {
        let compose = absinthe_project::detect::compose::FILES.iter().find_map(|f| std::fs::read_to_string(root.join(f)).ok().map(|t| (f.to_string(), t)));
        let services: Vec<(String, Option<String>)> = compose.as_ref().map(|(_, t)| absinthe_project::detect::compose::services(t).into_iter().map(|s| (s.name, s.image)).collect()).unwrap_or_default();
        Ok(detect::detect(&root, compose.as_ref().map(|(f, _)| (f.as_str(), services.as_slice()))))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Classified {
    start: usize,
    end: usize,
    kind: StmtKind,
    gate: Gate,
}

/// Each statement of `text` with what the connection does with it before sending: run, confirm (with why) or refuse.
#[tauri::command]
pub async fn db_classify(core: State<'_, Core>, id: String, text: String) -> Result<Vec<Classified>, String> {
    let p = list_profiles(&core).await?.into_iter().find(|p| p.id == id).ok_or("connexion inconnue")?;
    let d = dialect(p.engine).ok_or("une connexion Redis n'exécute pas de SQL")?;
    Ok(sql::split(d, &text).into_iter().map(|s| Classified { gate: gate(&p, &s.kind), start: s.range.start, end: s.range.end, kind: s.kind }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
    }

    #[tokio::test]
    async fn never_written_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("db").join("connections.toml");
        // The mock store, never the author's Credential Manager.
        let secrets = Arc::new(Secrets::with_store(keyring_core::mock::Store::new().unwrap(), "com.seoloon.absinthe.test", None));
        let lock = Mutex::new(());
        let (typed, in_url) = ("SENTINEL-typed-9f31", "SENTINEL-url-77c2");
        let mut p = Profile::new("a1", "prod", Engine::Postgres);
        (p.host, p.user) = (Some("db.example.com".into()), Some("app".into()));
        let saved = store_profile(&file, &lock, &secrets, p, Some(typed.into())).await.unwrap();
        assert_eq!(saved.secret.as_deref(), Some("db/a1"));
        let (mut q, pw) = profile::parse_url(&format!("postgres://u:{in_url}@h:5432/d")).unwrap();
        q.id = "b2".into();
        store_profile(&file, &lock, &secrets, q, pw).await.unwrap();
        // The keychain has them; nothing the core wrote has.
        assert_eq!(secrets.get("db/a1").unwrap().as_deref(), Some(typed));
        assert_eq!(secrets.get("db/b2").unwrap().as_deref(), Some(in_url));
        let files = walk(dir.path());
        assert!(files.iter().any(|f| f.ends_with("connections.toml")));
        for f in files {
            let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap()).into_owned();
            assert!(!text.contains(typed) && !text.contains(in_url), "{}", f.display());
        }
        // Forgotten on request.
        let forgotten = store_profile(&file, &lock, &secrets, profile::load(&file).unwrap().remove(0), Some(String::new())).await.unwrap();
        assert_eq!((forgotten.secret, secrets.get("db/a1").unwrap()), (None, None));
    }
}

// ---- SQL consoles: text and connection on disk, statements run by a task of the core ----

fn consoles(core: &Core) -> PathBuf {
    core.store.data_dir().join("db").join("consoles")
}

fn console_file(core: &Core, id: &str) -> Result<PathBuf, String> {
    let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    ok.then(|| consoles(core).join(format!("{id}.json"))).ok_or_else(|| "identifiant de console refusé".into())
}

#[derive(Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleDoc {
    pub connection: Option<String>,
    pub text: String,
}

/// A new console on `connection`, shown in `window`.
#[tauri::command]
pub async fn db_console_open(app: tauri::AppHandle, core: State<'_, Core>, window: WindowId, connection: Option<String>, text: Option<String>) -> Result<absinthe_core::registry::PanelInfo, String> {
    let ws = core.app.lock().unwrap().workspace_of(&window).ok_or("fenêtre sans projet")?;
    let console = new_id("console");
    let title = match &connection {
        Some(id) => list_profiles(&core).await?.into_iter().find(|p| &p.id == id).map_or("Console SQL".to_string(), |p| format!("{} · console", p.name)),
        None => "Console SQL".into(),
    };
    let doc = ConsoleDoc { connection, text: text.unwrap_or_default() };
    write_console(&core, &console, &doc).await?;
    let info = crate::windows::add_titled_panel(&core, ws, &window, None, absinthe_core::registry::PanelKind::SqlConsole { console }, None, title)?;
    crate::windows::schedule_save(&app, ws);
    Ok(info)
}

async fn write_console(core: &Core, id: &str, doc: &ConsoleDoc) -> Result<(), String> {
    let path = console_file(core, id)?;
    let bytes = serde_json::to_vec_pretty(doc).map_err(|e| e.to_string())?;
    blocking(move || absinthe_core::persist::write_atomic_sync(&path, &bytes).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn db_console_load(core: State<'_, Core>, console: String) -> Result<ConsoleDoc, String> {
    let path = console_file(&core, &console)?;
    blocking(move || match std::fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ConsoleDoc::default()),
        Err(e) => Err(e.to_string()),
    })
    .await
}

#[tauri::command]
pub async fn db_console_save(core: State<'_, Core>, console: String, connection: Option<String>, text: String) -> Result<(), String> {
    write_console(&core, &console, &ConsoleDoc { connection, text }).await
}

use absinthe_db::history::{Entry, History};
use absinthe_db::result::QueryState;
use tokio::sync::mpsc;

enum Cmd {
    More(usize),
    All,
    Cancel,
}

pub struct Run {
    tx: mpsc::UnboundedSender<Cmd>,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What a statement shows while it runs (the `dbQuery` event's `update`).
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Update {
    Statement { index: usize, sql: String },
    Columns { index: usize, columns: Vec<absinthe_db::result::Column> },
    Rows { index: usize, from: usize, rows: Vec<absinthe_db::result::Row> },
    State { index: usize, state: QueryState },
    Finished,
}

const FIRST_PAGE: usize = 500;
const PAGE: usize = 5_000;
/// « Tout charger »: what the core holds at most (also capped by bytes in the handle).
const ALL_CAP: usize = 2_000_000;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RunReply {
    Started,
    Confirm { statements: Vec<ConfirmStmt> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmStmt {
    text: String,
    reason: String,
    production: bool,
    connection: String,
}

fn history_file(core: &Core) -> PathBuf {
    core.store.data_dir().join("db").join("history.sqlite")
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_default()
}

/// Runs `sql` (one or several statements) of `console` on `connection`. Each statement is classified first: a read-only
/// connection refuses writes here, and what needs a confirmation comes back as `Confirm` (nothing is sent) until the
/// caller asks again with `confirmed`. Results arrive as `dbQuery` events; a result that is long stays paused after its
/// first rows until `db_run_control` asks for more.
#[tauri::command]
pub async fn db_run(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, console: String, connection: String, sql: String, confirmed: bool) -> Result<RunReply, String> {
    let p = list_profiles(&core).await?.into_iter().find(|p| p.id == connection).ok_or("connexion inconnue")?;
    let d = dialect(p.engine).ok_or("une connexion Redis n'exécute pas de SQL")?;
    let stmts: Vec<(String, StmtKind)> = sql::split(d, &sql).into_iter().map(|s| (sql[s.range].to_string(), s.kind)).collect();
    if stmts.is_empty() {
        return Err("rien à exécuter".into());
    }
    let mut ask = Vec::new();
    for (text, kind) in &stmts {
        match gate(&p, kind) {
            Gate::Run => {}
            Gate::Refuse { message } => return Err(message),
            Gate::Confirm { reason, production } => ask.push(ConfirmStmt { text: text.clone(), reason, production, connection: p.name.clone() }),
        }
    }
    if !ask.is_empty() && !confirmed {
        return Ok(RunReply::Confirm { statements: ask });
    }
    let session = sql_session(&core, secrets.inner(), &connection).await?;
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (sink, name, history) = (core.sink.clone(), console.clone(), history_file(&core));
    let task = tauri::async_runtime::spawn(async move {
        let emit = |u: Update| sink.to_all(CoreEvent::DbQuery { console: name.clone(), update: serde_json::to_value(u).unwrap_or_default() });
        'script: for (index, (text, _)) in stmts.into_iter().enumerate() {
            emit(Update::Statement { index, sql: text.clone() });
            let mut q = match session.execute(&text).await {
                Ok(q) => q,
                Err(e) => {
                    emit(Update::State { index, state: QueryState::Failed { message: e.message, position: e.position } });
                    break;
                }
            };
            let (mut sent, mut columns_sent, mut want) = (0, false, FIRST_PAGE);
            loop {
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
                // Paused: nothing is read until the window asks.
                match rx.recv().await {
                    Some(Cmd::More(n)) => want = n,
                    Some(Cmd::All) => want = ALL_CAP,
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
    // A new run of the console stops the one before it (its task is aborted, which closes its handle).
    core.db.runs.lock().unwrap().insert(console, Run { tx, task });
    Ok(RunReply::Started)
}

/// `more` (`n` rows), `all` or `cancel` for the statement of `console` that is running or paused.
#[tauri::command]
pub fn db_run_control(core: State<'_, Core>, console: String, command: String, n: Option<usize>) -> Result<(), String> {
    let runs = core.db.runs.lock().unwrap();
    let run = runs.get(&console).ok_or("aucune requête en cours")?;
    let cmd = match command.as_str() {
        "more" => Cmd::More(n.unwrap_or(PAGE).clamp(1, ALL_CAP)),
        "all" => Cmd::All,
        "cancel" => Cmd::Cancel,
        other => return Err(format!("commande inconnue : {other}")),
    };
    run.tx.send(cmd).map_err(|_| "la requête est terminée".to_string())
}

#[tauri::command]
pub async fn db_history(core: State<'_, Core>, connection: String, filter: String) -> Result<Vec<Entry>, String> {
    let path = history_file(&core);
    blocking(move || History::open(&path).and_then(|h| h.search(&connection, &filter, 200)).map_err(|e| e.to_string())).await
}

/// Runs a read-only statement again and writes everything it returns to `path` (CSV, JSON or Markdown).
#[tauri::command]
pub async fn db_export(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, connection: String, sql: String, format: String, path: String) -> Result<u64, String> {
    let p = list_profiles(&core).await?.into_iter().find(|p| p.id == connection).ok_or("connexion inconnue")?;
    let d = dialect(p.engine).ok_or("une connexion Redis n'exécute pas de SQL")?;
    if !matches!(sql::classify(d, &sql), StmtKind::Read) {
        return Err("seule une lecture peut être exportée".into());
    }
    let format = match format.as_str() {
        "csv" => absinthe_db::export::Format::Csv,
        "json" => absinthe_db::export::Format::Json,
        "markdown" => absinthe_db::export::Format::Markdown,
        other => return Err(format!("format inconnu : {other}")),
    };
    let session = sql_session(&core, secrets.inner(), &connection).await?;
    let mut q = session.execute(&sql).await.map_err(|e| e.message)?;
    q.all(usize::MAX).await;
    if let QueryState::Failed { message, .. } = &q.state {
        return Err(message.clone());
    }
    let (columns, rows) = (q.columns.clone(), std::mem::take(&mut q.rows));
    let n = rows.len() as u64;
    blocking(move || {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
        absinthe_db::export::write(&columns, &rows, format, if matches!(format, absinthe_db::export::Format::Csv) { "" } else { "NULL" }, &mut out).map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut out).map_err(|e| e.to_string())
    })
    .await?;
    Ok(n)
}

/// Tables and their columns, for the editor's completion.
#[tauri::command]
pub async fn db_schema(core: State<'_, Core>, secrets: State<'_, Arc<Secrets>>, connection: String) -> Result<HashMap<String, Vec<String>>, String> {
    let p = list_profiles(&core).await?.into_iter().find(|p| p.id == connection).ok_or("connexion inconnue")?;
    let sql = match p.engine {
        Engine::Postgres => "select table_name::text, column_name::text from information_schema.columns where table_schema not in ('pg_catalog','information_schema') order by table_name, ordinal_position",
        Engine::Mysql | Engine::Mariadb => "select table_name, column_name from information_schema.columns where table_schema = database() order by table_name, ordinal_position",
        Engine::Sqlite => "select m.name, p.name from sqlite_master m, pragma_table_info(m.name) p where m.type in ('table','view') order by m.name, p.cid",
        Engine::Redis => return Ok(HashMap::new()),
    };
    let session = sql_session(&core, secrets.inner(), &connection).await?;
    let mut q = session.execute(sql).await.map_err(|e| e.message)?;
    q.all(200_000).await;
    if let QueryState::Failed { message, .. } = &q.state {
        return Err(message.clone());
    }
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for row in &q.rows {
        if let [absinthe_db::result::Cell::Text { text: t }, absinthe_db::result::Cell::Text { text: c }] = row.as_slice() {
            out.entry(t.clone()).or_default().push(c.clone());
        }
    }
    Ok(out)
}

/// The statement of `text` the cursor is in (`cursor`: UTF-16 units, as the editor counts), cut by the same rules as a
/// run (strings, comments, `$$…$$` do not end it).
#[tauri::command]
pub async fn db_statement_at(core: State<'_, Core>, connection: String, text: String, cursor: usize) -> Result<String, String> {
    let p = list_profiles(&core).await?.into_iter().find(|p| p.id == connection).ok_or("connexion inconnue")?;
    let d = dialect(p.engine).ok_or("une connexion Redis n'exécute pas de SQL")?;
    let byte = text.char_indices().scan(0usize, |units, (i, c)| { let at = *units; *units += c.len_utf16(); Some((at, i)) }).find(|(u, _)| *u >= cursor).map_or(text.len(), |(_, i)| i);
    let stmts = sql::split(d, &text);
    sql::statement_at(&stmts, byte).map(|s| text[s.range.clone()].to_string()).ok_or_else(|| "aucune instruction ici".to_string())
}
