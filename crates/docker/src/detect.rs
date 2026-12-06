//! Where the engine is and in which state: `DOCKER_HOST`, then the user's current context, then the usual defaults.
use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;

use crate::engine::Engine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

pub struct DetectEnv {
    pub docker_host: Option<String>,
    /// The user's `docker` command, when found on the `PATH`.
    pub cli: Option<PathBuf>,
    pub home: PathBuf,
    pub os: Os,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DockerState {
    Running { version: String, context: Option<String>, endpoint: String },
    /// The command or the application is there, the engine is silent.
    Stopped { app: Option<StartHint> },
    NotInstalled,
    /// The engine answers but there is no `docker` command: Compose and `pull` are off.
    CliMissing { endpoint: String },
    Error { message: String },
}

/// How to start the engine's application: a program to launch with its arguments.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StartHint {
    pub program: String,
    pub args: Vec<String>,
}

/// The endpoints to try, best first: `DOCKER_HOST` alone when set, else the context's, else the system's defaults.
pub fn candidates(env: &DetectEnv, context_endpoint: Option<&str>) -> Vec<String> {
    if let Some(h) = env.docker_host.as_deref().filter(|h| !h.is_empty()) {
        return vec![h.to_string()];
    }
    let mut v: Vec<String> = context_endpoint.into_iter().map(String::from).collect();
    let home = env.home.to_string_lossy().replace('\\', "/");
    let defaults: Vec<String> = match env.os {
        Os::Windows => vec!["npipe:////./pipe/docker_engine".into()],
        Os::Mac => vec![
            "unix:///var/run/docker.sock".into(),
            format!("unix://{home}/.docker/run/docker.sock"),
            format!("unix://{home}/.orbstack/run/docker.sock"),
            format!("unix://{home}/.colima/default/docker.sock"),
        ],
        Os::Linux => vec!["unix:///var/run/docker.sock".into(), format!("unix://{home}/.docker/run/docker.sock")],
    };
    for d in defaults {
        if !v.contains(&d) {
            v.push(d);
        }
    }
    v
}

/// `docker context inspect` output (`.Endpoints.docker`) → the endpoint's `Host`.
pub fn context_host(json: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(json).ok()?.get("Host")?.as_str().map(String::from)
}

/// The application to start for `Stopped`, if one is installed.
pub fn start_hint(env: &DetectEnv, exists: impl Fn(&std::path::Path) -> bool) -> Option<StartHint> {
    match env.os {
        Os::Windows => {
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| env.home.join("AppData/Local"));
            let programs = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| "C:/Program Files".into());
            [local.join("Programs/DockerDesktop/Docker Desktop.exe"), programs.join("Docker/Docker/Docker Desktop.exe")]
                .into_iter()
                .find(|p| exists(p))
                .map(|p| StartHint { program: p.to_string_lossy().into_owned(), args: vec![] })
        }
        Os::Mac => {
            let app = |n: &str| PathBuf::from(format!("/Applications/{n}.app"));
            ["Docker", "OrbStack"].into_iter().find(|n| exists(&app(n))).map(|n| StartHint { program: "open".into(), args: vec!["-a".into(), n.into()] })
        }
        Os::Linux => None,
    }
}

/// The command to propose when Docker is missing (shown, confirmed, run in a visible terminal).
pub fn install_command(os: Os) -> Vec<String> {
    match os {
        Os::Windows => ["winget", "install", "-e", "--id", "Docker.DockerDesktop"].map(String::from).to_vec(),
        Os::Mac => ["brew", "install", "--cask", "docker"].map(String::from).to_vec(),
        Os::Linux => vec![],
    }
}

async fn context_endpoint(cli: &std::path::Path) -> (Option<String>, Option<String>) {
    let run = |args: &[&str]| {
        let mut cmd = absinthe_core::process::command(cli);
        cmd.args(args);
        async move { tokio::time::timeout(Duration::from_secs(5), cmd.output()).await.ok()?.ok().filter(|o| o.status.success()) }
    };
    let host = run(&["context", "inspect", "--format", "{{json .Endpoints.docker}}"]).await.and_then(|o| context_host(&String::from_utf8_lossy(&o.stdout)));
    let name = run(&["context", "show"]).await.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    (host, name)
}

pub async fn detect(env: &DetectEnv) -> DockerState {
    let (ctx_host, ctx_name) = match (&env.docker_host, &env.cli) {
        (None, Some(cli)) => context_endpoint(cli).await,
        _ => (None, None),
    };
    for endpoint in candidates(env, ctx_host.as_deref()) {
        let Ok(engine) = Engine::connect(&endpoint) else { continue };
        if let Ok(Ok(version)) = tokio::time::timeout(Duration::from_secs(3), engine.version()).await {
            return match env.cli {
                Some(_) => DockerState::Running { version, context: ctx_name, endpoint },
                None => DockerState::CliMissing { endpoint },
            };
        }
    }
    let app = start_hint(env, |p| p.exists());
    if env.cli.is_some() || app.is_some() { DockerState::Stopped { app } } else { DockerState::NotInstalled }
}
