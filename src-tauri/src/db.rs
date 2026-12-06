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
