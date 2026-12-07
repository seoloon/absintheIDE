//! SSH hosts: connecting (the host-key and password questions go to the window, the answer comes back through
//! `ssh_answer`) and registering the connection as the host of `ssh://alias/...` projects.
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::WindowId;
use absinthe_remote::config::{self, SshFiles};
use absinthe_remote::connection::{Answer, Connection, Prompt, Prompter};
use async_trait::async_trait;
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::state::Core;

static PENDING: OnceLock<Mutex<HashMap<String, oneshot::Sender<Answer>>>> = OnceLock::new();
fn pending() -> &'static Mutex<HashMap<String, oneshot::Sender<Answer>>> {
    PENDING.get_or_init(Default::default)
}

struct WindowPrompter {
    core: Arc<dyn absinthe_core::events::EventSink>,
    window: WindowId,
    alias: String,
}

#[async_trait]
impl Prompter for WindowPrompter {
    async fn ask(&self, prompt: Prompt) -> Answer {
        let id = format!("ssh-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let (tx, rx) = oneshot::channel();
        pending().lock().unwrap().insert(id.clone(), tx);
        let value = match prompt {
            Prompt::HostKey { host, fingerprint, key_type } => serde_json::json!({ "kind": "hostKey", "host": host, "fingerprint": fingerprint, "keyType": key_type }),
            Prompt::Passphrase { key } => serde_json::json!({ "kind": "passphrase", "key": key }),
            Prompt::Password { user, host } => serde_json::json!({ "kind": "password", "user": user, "host": host }),
        };
        self.core.to_window(&self.window, CoreEvent::SshPrompt { id: id.clone(), alias: self.alias.clone(), prompt: value });
        // A closed window drops the sender: that is a refusal.
        rx.await.unwrap_or(Answer::No)
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default())
}

#[tauri::command]
pub fn ssh_hosts() -> Vec<String> {
    config::hosts(&SshFiles::for_home(&home())).into_iter().map(|h| h.name).collect()
}

/// `answer`: `"yes"`, `"no"`, or the secret typed.
#[tauri::command]
pub fn ssh_answer(id: String, yes: Option<bool>, secret: Option<String>) {
    if let Some(tx) = pending().lock().unwrap().remove(&id) {
        let _ = tx.send(match (secret, yes) {
            (Some(s), _) => Answer::Secret(s),
            (None, Some(true)) => Answer::Yes,
            _ => Answer::No,
        });
    }
}

#[tauri::command]
pub async fn ssh_connect(app: AppHandle, window: WindowId, alias: String) -> Result<(), String> {
    if let Some(conn) = absinthe_remote::host::connection(&alias)
        && conn.status().await == absinthe_remote::connection::Status::Connected
    {
        return Ok(());
    }
    let (cfg, _unknown) = config::resolve(&alias, &SshFiles::for_home(&home()))?;
    let ssh = home().join(".ssh");
    let defaults: Vec<PathBuf> = ["id_ed25519", "id_ecdsa", "id_rsa"].iter().map(|n| ssh.join(n)).collect();
    let (hosts, sink) = {
        let core = app.state::<Core>();
        (core.hosts.clone(), core.sink.clone())
    };
    let prompter = Arc::new(WindowPrompter { core: sink, window, alias: alias.clone() });
    let conn: Arc<Connection> = Connection::open(&cfg, &defaults, prompter).await.map_err(|e| e.to_string())?;
    hosts.register(&alias, absinthe_remote::host::ssh_host(conn));
    LAST_ERROR.lock().unwrap().remove(&alias);
    app.state::<Core>().sink.to_all(CoreEvent::SshStatus { alias, state: "connected".into(), message: None });
    watch_links(app);
    Ok(())
}

#[tauri::command]
pub async fn ssh_disconnect(app: AppHandle, alias: String) {
    app.state::<Core>().hosts.remove(&alias);
    if let Some(conn) = absinthe_remote::host::connection(&alias) {
        conn.close().await;
    }
    absinthe_remote::host::forget(&alias);
    FORWARDS.lock().unwrap().retain(|(a, _), _| *a != alias);
    app.state::<Core>().sink.to_all(CoreEvent::SshStatus { alias, state: "offline".into(), message: None });
}

#[derive(serde::Serialize)]
pub struct Inspect {
    processes: Vec<absinthe_remote::inspect::Proc>,
    ports: Vec<absinthe_remote::inspect::Port>,
    /// `(remote port, local port)` forwarded now.
    forwards: Vec<(u16, u16)>,
}

static FORWARDS: std::sync::LazyLock<Mutex<HashMap<(String, u16), absinthe_remote::tunnel::Tunnel>>> = std::sync::LazyLock::new(Default::default);

/// The host's busiest processes, listening ports and the ports forwarded here.
#[tauri::command]
pub async fn ssh_inspect(alias: String) -> Result<Inspect, String> {
    let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.ssh.the_host_is_not_connected", alias = alias))?;
    let (processes, ports) = tokio::join!(absinthe_remote::inspect::processes(&conn), absinthe_remote::inspect::ports(&conn));
    let forwards = FORWARDS.lock().unwrap().iter().filter(|((a, _), _)| *a == alias).map(|((_, p), t)| (*p, t.port)).collect();
    Ok(Inspect { processes, ports, forwards })
}

/// Makes remote `port` reachable on this machine's loopback (`ssh -L`); returns the local port. Closed with the host.
#[tauri::command]
pub async fn ssh_forward(alias: String, port: u16, stop: bool) -> Result<u16, String> {
    if stop {
        FORWARDS.lock().unwrap().remove(&(alias, port));
        return Ok(0);
    }
    let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.ssh.the_host_is_not_connected", alias = alias))?;
    let t = absinthe_remote::tunnel::Tunnel::open(conn, absinthe_remote::tunnel::Target::Tcp("127.0.0.1".into(), port)).await.map_err(|e| e.to_string())?;
    let local = t.port;
    FORWARDS.lock().unwrap().insert((alias, port), t);
    Ok(local)
}

/// What the « Hôtes » dialog and the status bar show.
#[derive(serde::Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostState {
    alias: String,
    /// `connected`, `reconnecting`, `offline` (in `~/.ssh/config`, not connected).
    state: String,
    message: Option<String>,
    /// Projects open on it in this application.
    projects: usize,
}

#[tauri::command]
pub async fn ssh_status(app: AppHandle) -> Vec<HostState> {
    let core = app.state::<Core>();
    let mut out = Vec::new();
    for alias in absinthe_remote::host::connected() {
        let Some(conn) = absinthe_remote::host::connection(&alias) else { continue };
        let state = if conn.status().await == absinthe_remote::connection::Status::Connected { "connected" } else { "reconnecting" };
        let projects = core.app.lock().unwrap().workspaces().filter(|w| absinthe_core::host::split_virtual(&w.root).is_some_and(|(h, _)| h == alias)).count();
        out.push(HostState { alias, state: state.into(), message: LAST_ERROR.lock().unwrap().get(&conn.config.alias).cloned(), projects });
    }
    out
}

static LAST_ERROR: std::sync::LazyLock<Mutex<HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);
static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While any host is connected: its link is checked every 2 s, a change is announced, and a dropped link is
/// reconnected (1, 2, 4… 30 s apart) as long as a project is open on it. The agent and the keys answer by themselves; a
/// password or passphrase is asked again in the window.
fn watch_links(app: AppHandle) {
    if WATCHING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut last: HashMap<String, String> = HashMap::new();
        let mut backoff: HashMap<String, (u64, std::time::Instant)> = HashMap::new();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let core = app.state::<Core>();
            let aliases = absinthe_remote::host::connected();
            if aliases.is_empty() && last.is_empty() {
                WATCHING.store(false, std::sync::atomic::Ordering::SeqCst);
                return;
            }
            last.retain(|a, _| aliases.contains(a));
            for alias in aliases {
                let Some(conn) = absinthe_remote::host::connection(&alias) else { continue };
                let mut state = if conn.status().await == absinthe_remote::connection::Status::Connected { "connected" } else { "reconnecting" }.to_string();
                if state == "reconnecting" {
                    let wanted = core.app.lock().unwrap().workspaces().any(|w| absinthe_core::host::split_virtual(&w.root).is_some_and(|(h, _)| h == alias));
                    let (wait, since) = backoff.get(&alias).copied().unwrap_or((1, std::time::Instant::now() - std::time::Duration::from_secs(60)));
                    if wanted && since.elapsed().as_secs() >= wait {
                        match conn.ensure().await {
                            Ok(()) => {
                                backoff.remove(&alias);
                                LAST_ERROR.lock().unwrap().remove(&alias);
                                state = "connected".into();
                            }
                            Err(e) => {
                                backoff.insert(alias.clone(), ((wait * 2).min(30), std::time::Instant::now()));
                                LAST_ERROR.lock().unwrap().insert(alias.clone(), e.to_string());
                            }
                        }
                    }
                }
                if last.get(&alias) != Some(&state) {
                    last.insert(alias.clone(), state.clone());
                    let message = LAST_ERROR.lock().unwrap().get(&alias).cloned();
                    core.sink.to_all(CoreEvent::SshStatus { alias: alias.clone(), state, message });
                }
            }
        }
    });
}
