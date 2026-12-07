//! « Docker » (conception phase 5 §2): the core detects the engine when a window asks (the panel opens, or a terminal
//! line starts with `docker`), keeps its snapshot up to date from the engine's events, follows one container's log,
//! and types what the user confirmed (Compose, `exec`, `pull`, the installation) in a visible terminal. Nothing here
//! connects to Docker at startup.
use absinthe_i18n::tr;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::WindowId;
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use absinthe_docker::completion::DockerCompletion;
use absinthe_docker::compose::{self, ComposeAction};
use absinthe_docker::detect::{self, DetectEnv, Os};
use absinthe_docker::logs::Follower;
use absinthe_docker::model::{confirm_remove, Stats};
use absinthe_docker::watch::{DockerView, Watcher};
use absinthe_docker::{Action, DockerState, Engine};
use absinthe_project::complete::CompletionSource;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::state::Core;

struct Completion {
    docker: Arc<DockerCompletion>,
    list: Vec<Arc<dyn CompletionSource>>,
}

static COMPLETION: LazyLock<Completion> = LazyLock::new(|| {
    let docker = Arc::new(DockerCompletion::default());
    Completion { docker: docker.clone(), list: vec![docker] }
});

/// The terminal's completion sources beyond the core's own.
pub fn sources() -> &'static [Arc<dyn CompletionSource>] {
    &COMPLETION.list
}

const APPROVED: &str = "compose-approved";

struct Live {
    endpoint: String,
    watcher: Watcher,
    forward: tauri::async_runtime::JoinHandle<()>,
    /// The followed container: at most one, the panel's log.
    logs: Option<(String, Follower, tauri::async_runtime::JoinHandle<()>)>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.forward.abort();
        if let Some((_, _, emitter)) = &self.logs {
            emitter.abort();
        }
    }
}

#[derive(Default)]
pub struct Docker {
    live: tokio::sync::Mutex<Option<Live>>,
    /// The SSH host whose Docker the panel shows (`None`: this machine's).
    host: std::sync::Mutex<Option<String>>,
    /// A background opening was started (once per session).
    warmed: std::sync::atomic::AtomicBool,
}

/// Opens Docker in the background (once), so a completion has names to offer from the next keystroke on.
pub fn warm(app: AppHandle) {
    use tauri::Manager;
    if app.state::<Core>().docker.warmed.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let _ = ensure_open(&app.state::<Core>()).await;
    });
}

/// Docker answers (what the home screen says about a project with services).
pub(crate) async fn is_running() -> bool {
    matches!(detect::detect(&env()).await, DockerState::Running { .. })
}

fn env() -> DetectEnv {
    DetectEnv {
        docker_host: std::env::var("DOCKER_HOST").ok(),
        cli: absinthe_project::detect::which("docker"),
        home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into).unwrap_or_default(),
        os: Os::current(),
    }
}

/// The engine's state and snapshot (what the `dockerView` event carries); starts the watching when the engine answers.
/// Asked again (« Réessayer »), it detects again while nothing is watched.
#[tauri::command]
pub async fn docker_open(core: State<'_, Core>) -> Result<DockerView, String> {
    ensure_open(&core).await
}

pub async fn ensure_open(core: &Core) -> Result<DockerView, String> {
    let mut live = core.docker.live.lock().await;
    if let Some(l) = live.as_ref() {
        return Ok(l.watcher.view());
    }
    let remote = current_host(core);
    let state = match &remote {
        Some(alias) => {
            let conn = absinthe_remote::host::connection(alias).ok_or_else(|| tr!("rs.app.docker.the_host_is_not_connected", alias = alias))?;
            // Each engine connection is its own SSH channel to the host's socket: no port opens on this machine, so no
            // other local process can reach the Docker API. shortcut: the standard socket (rootless Docker needs its path).
            let target = absinthe_remote::tunnel::Target::Unix("/var/run/docker.sock".into());
            absinthe_docker::dial::register(alias, Arc::new(move || {
                let (conn, target) = (conn.clone(), target.clone());
                Box::pin(async move {
                    let channel = conn.open_forward(&target, "127.0.0.1", 0).await.map_err(|e| std::io::Error::other(e.to_string()))?;
                    Ok(Box::new(channel.into_stream()) as Box<dyn absinthe_docker::dial::Stream>)
                })
            }));
            let endpoint = format!("dial://{alias}");
            match Engine::connect(&endpoint).map_err(|e| e.to_string())?.version().await {
                Ok(version) => DockerState::Running { version, context: Some(format!("ssh://{alias}")), endpoint },
                Err(e) => return Ok(DockerView { state: DockerState::Error { message: tr!("rs.app.docker.docker_does_not_answer_on", alias = alias, e = e) }, snapshot: None }),
            }
        }
        None => detect::detect(&env()).await,
    };
    let (endpoint, context) = match &state {
        DockerState::Running { endpoint, context, .. } => (endpoint.clone(), context.clone()),
        DockerState::CliMissing { endpoint } => (endpoint.clone(), None),
        _ => return Ok(DockerView { state, snapshot: None }),
    };
    let watcher = Watcher::start(endpoint.clone(), context, Duration::from_millis(200), Duration::from_secs(1));
    let (mut rx, sink) = (watcher.subscribe(), core.sink.clone());
    let forward = tauri::async_runtime::spawn(async move {
        while rx.changed().await.is_ok() {
            let view = rx.borrow_and_update().clone();
            COMPLETION.docker.update(view.snapshot.clone());
            sink.to_all(CoreEvent::DockerView { view: serde_json::to_value(&view).unwrap_or_default() });
        }
    });
    *live = Some(Live { endpoint, watcher, forward, logs: None });
    Ok(DockerView { state, snapshot: None })
}

pub(crate) fn current_host(core: &Core) -> Option<String> {
    core.docker.host.lock().unwrap().clone()
}

/// The hosts the panel can show: this machine and the connected SSH hosts, and which one it shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerHosts {
    current: Option<String>,
    connected: Vec<String>,
}

#[tauri::command]
pub fn docker_hosts(core: State<'_, Core>) -> DockerHosts {
    DockerHosts { current: current_host(&core), connected: absinthe_remote::host::connected() }
}

/// « Machine »: shows the Docker of SSH host `host` (`None`: this machine's). The previous engine is closed first.
#[tauri::command]
pub async fn docker_use_host(core: State<'_, Core>, host: Option<String>) -> Result<DockerView, String> {
    *core.docker.host.lock().unwrap() = host;
    *core.docker.live.lock().await = None;
    ensure_open(&core).await
}

pub(crate) async fn engine(core: &Core) -> Result<Engine, String> {
    let live = core.docker.live.lock().await;
    let l = live.as_ref().ok_or(tr!("rs.app.docker.docker_is_not_open"))?;
    Engine::connect(&l.endpoint).map_err(|e| e.to_string())
}

/// `action`: `start`, `stop`, `restart` or `remove` (which needs `confirm`, the container's name typed in the box that
/// names it; `volumes`: with its anonymous volumes).
#[tauri::command]
pub async fn docker_act(core: State<'_, Core>, id: String, action: String, confirm: Option<String>, volumes: bool) -> Result<(), String> {
    let action = match action.as_str() {
        "start" => Action::Start,
        "stop" => Action::Stop,
        "restart" => Action::Restart,
        "remove" => {
            let snapshot = core.docker.live.lock().await.as_ref().and_then(|l| l.watcher.view().snapshot).ok_or(tr!("rs.app.docker.docker_is_not_open"))?;
            confirm_remove(&snapshot, &id, confirm.as_deref().unwrap_or("")).map_err(|e| e.to_string())?;
            Action::Remove { volumes }
        }
        other => return Err(tr!("rs.app.docker.unknown_action", other = other)),
    };
    engine(&core).await?.act(&id, action).await.map_err(|e| e.to_string())
}

/// Follows `id`'s log (`None`: stops following): new lines arrive as `dockerLogs` events every 50 ms, from sequence 0.
#[tauri::command]
pub async fn docker_logs(core: State<'_, Core>, id: Option<String>) -> Result<(), String> {
    let engine = Arc::new(engine(&core).await?);
    let mut live = core.docker.live.lock().await;
    let l = live.as_mut().ok_or(tr!("rs.app.docker.docker_is_not_open"))?;
    if let Some((_, _, emitter)) = l.logs.take() {
        emitter.abort();
    }
    let Some(id) = id else { return Ok(()) };
    let follower = Follower::start(engine, id.clone(), Duration::from_secs(1));
    let (sink, container) = (core.sink.clone(), id.clone());
    let reader = follower.reader();
    let emitter = tauri::async_runtime::spawn(async move {
        let mut seq = 0;
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let (lines, next) = reader.read_from(seq);
            if !lines.is_empty() {
                seq = next;
                sink.to_all(CoreEvent::DockerLogs { container: container.clone(), lines: serde_json::to_value(lines).unwrap_or_default(), next });
            }
        }
    });
    l.logs = Some((id, follower, emitter));
    Ok(())
}

/// CPU and memory of up to 20 running containers (the panel asks every 2 s for those it shows).
#[tauri::command]
pub async fn docker_stats(core: State<'_, Core>, ids: Vec<String>) -> Result<Vec<Stats>, String> {
    let ids: Vec<String> = ids.into_iter().take(20).collect();
    Ok(engine(&core).await?.stats_once(&ids).await)
}

#[tauri::command]
pub async fn docker_inspect(core: State<'_, Core>, id: String) -> Result<serde_json::Value, String> {
    engine(&core).await?.inspect(&id).await.map_err(|e| e.to_string())
}

/// « Démarrer Docker Desktop »: starts the installed application (it keeps running on its own).
#[tauri::command]
pub async fn docker_start_engine() -> Result<(), String> {
    let hint = detect::start_hint(&env(), |p| p.exists()).ok_or(tr!("rs.app.docker.no_docker_application_found"))?;
    // `std::process`, not the core's: the application must outlive its handle.
    std::process::Command::new(hint.program).args(hint.args).spawn().map(drop).map_err(|e| e.to_string())
}

/// The installation command to show before it is typed (`docker_terminal` `install`).
#[tauri::command]
pub fn docker_install_command() -> String {
    detect::install_command(Os::current()).join(" ")
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TerminalRequest {
    Install,
    Exec { id: String },
    Pull { image: String },
    /// `action`: `up`, `stop`, `restart`, `down`, `downVolumes` or `logs`. `approved`: the fingerprint of the file the
    /// user saw in the box that lists its services (the first `up` of a file this machine has not seen).
    Compose { action: String, services: Vec<String>, approved: Option<String> },
}

/// Names the engine and Compose accept: nothing the shell could read as more than one word.
fn plain(s: &str) -> Result<&str, String> {
    let ok = !s.is_empty() && s.len() <= 255 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@-".contains(c)) && !s.starts_with('-');
    ok.then_some(s).ok_or_else(|| tr!("rs.app.docker.name_refused", s = format!("{:?}", s)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeInfo {
    file: Option<String>,
    project: String,
    /// Fingerprint of the file's text.
    hash: String,
    /// Run before from this project (or written by the user: nothing to confirm).
    approved: bool,
    services: Vec<absinthe_project::detect::Service>,
}

/// The project's Compose file: its services, and whether the user already allowed this text to run here.
#[tauri::command]
pub async fn compose_info(core: State<'_, Core>, window: WindowId) -> Result<ComposeInfo, String> {
    let (_, root) = crate::project::project(&core, &window)?;
    let found = compose_file(&root).await;
    let (file, text) = found.unzip();
    let text = text.unwrap_or_default();
    let hash = absinthe_core::persist::fingerprint(text.as_bytes());
    let store = core.store.clone();
    let approved = file.is_some() && tokio::task::spawn_blocking({
        let (root, hash) = (root.clone(), hash.clone());
        move || store.is_approved(&root, APPROVED, &hash)
    })
    .await
    .unwrap_or(false);
    Ok(ComposeInfo { file, project: project_name(&root), hash, approved, services: compose::services(&text) })
}

async fn compose_file(root: &std::path::Path) -> Option<(String, String)> {
    for f in compose::FILES {
        if let Ok(text) = tokio::fs::read_to_string(root.join(f)).await {
            return Some((f.to_string(), text));
        }
    }
    None
}

/// What Compose names the project by default: the folder's name, lower case, without what it refuses.
fn project_name(root: &std::path::Path) -> String {
    let n: String = root.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
    n.trim_start_matches(['-', '_']).to_string()
}

/// Types what the user confirmed in a new, visible terminal of the project (focused by the caller).
#[tauri::command]
pub async fn docker_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, request: TerminalRequest) -> Result<PanelInfo, String> {
    let (_, root) = crate::project::project(&core, &window)?;
    let line = match request {
        TerminalRequest::Install => detect::install_command(Os::current()).join(" "),
        TerminalRequest::Exec { id } => format!("docker exec -it {} sh -c \"command -v bash >/dev/null 2>&1 && exec bash || exec sh\"", plain(&id)?),
        TerminalRequest::Pull { image } => format!("docker pull {}", plain(&image)?),
        TerminalRequest::Compose { action, services, approved } => {
            // The file belongs to the project: its images, mounts and ports run on this machine.
            crate::project::require_trust(&core, &root).await?;
            let (file, text) = compose_file(&root).await.ok_or(tr!("rs.app.docker.no_compose_file_in_the"))?;
            let hash = absinthe_core::persist::fingerprint(text.as_bytes());
            let action = match action.as_str() {
                "up" => ComposeAction::Up { services: services.iter().map(|s| plain(s).map(String::from)).collect::<Result<_, _>>()? },
                "stop" => ComposeAction::Stop,
                "restart" => ComposeAction::Restart,
                "down" => ComposeAction::Down { volumes: false },
                "downVolumes" => ComposeAction::Down { volumes: true },
                "logs" => ComposeAction::Logs,
                other => return Err(tr!("rs.app.docker.unknown_action", other = other)),
            };
            if matches!(action, ComposeAction::Up { .. }) {
                let (store, r, h) = (core.store.clone(), root.clone(), hash.clone());
                let seen = tokio::task::spawn_blocking(move || store.is_approved(&r, APPROVED, &h)).await.unwrap_or(false);
                if !seen {
                    if approved.as_deref() != Some(hash.as_str()) {
                        return Err(tr!("rs.app.docker.this_compose_file_has_never").into());
                    }
                    let store = core.store.clone();
                    let (r, h) = (root.clone(), hash.clone());
                    tokio::task::spawn_blocking(move || store.approve(&r, APPROVED, &h)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
                }
            }
            plain(&project_name(&root))?;
            compose::command(std::path::Path::new(&file), &project_name(&root), action).join(" ")
        }
    };
    let info = crate::terminals::open_in(app.clone(), core, terms, window, None, false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, line).await?;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_shell_syntax_are_refused() {
        assert!(plain("postgres:17-alpine").is_ok() && plain("ghcr.io/a/b@sha256:abc").is_ok());
        for bad in ["", "a b", "a;b", "$(x)", "-rf", "a\"b", "a`b", "a|b"] {
            assert!(plain(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn compose_project_name_follows_the_folder() {
        assert_eq!(project_name(std::path::Path::new("/p/My App.v2")), "myappv2");
        assert_eq!(project_name(std::path::Path::new("/p/_x")), "x");
    }
}
