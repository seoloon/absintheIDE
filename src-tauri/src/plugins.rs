//! The plugins in the application: the store in `<data>/plugins`, their commands, and what the WebAssembly may reach.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use absinthe_core::ids::WindowId;
use absinthe_core::registry::PanelKind;
use absinthe_plugins::contributions::{Merged, merge};
use absinthe_plugins::host::{Host, Plugin, Runtime};
use absinthe_plugins::manifest::{API_VERSION, Manifest};
use absinthe_plugins::resolve::{Status, resolve};
use absinthe_plugins::store::{Installed, Plan, Store};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;
use absinthe_core::terminal::Terminals;

type Instance = Arc<Mutex<(Plugin, Arc<AppHost>)>>;

#[derive(Default)]
pub struct Plugins {
    /// Created at the first command that needs WebAssembly.
    runtime: OnceLock<Result<Runtime, String>>,
    /// One instance per plugin and project; cleared by any change to the installed plugins.
    loaded: Mutex<HashMap<(String, PathBuf), Instance>>,
}

pub fn store(data: &Path) -> Store {
    Store::new(data.join("plugins"))
}

fn app_store(app: &AppHandle) -> Result<Store, String> {
    Ok(store(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

fn active(installed: &[Installed]) -> Vec<&Installed> {
    let manifests: Vec<Manifest> = installed.iter().map(|i| i.manifest.clone()).collect();
    let disabled = installed.iter().filter(|i| !i.enabled).map(|i| i.manifest.id.clone()).collect();
    let status = resolve(&manifests, &disabled, &API_VERSION);
    installed.iter().filter(|i| status.get(&i.manifest.id) == Some(&Status::Active)).collect()
}

/// What the active plugins declare.
pub fn merged(data: &Path) -> Merged {
    let installed = store(data).list();
    // With what the user granted, not what is asked: a revoked program starts no server.
    let active: Vec<(Manifest, &Path)> = active(&installed).iter().map(|i| (i.effective(), i.dir.as_path())).collect();
    merge(&active.iter().map(|(m, dir)| (m, *dir)).collect::<Vec<_>>())
}

struct AppHost {
    app: AppHandle,
    window: WindowId,
    root: PathBuf,
    trusted: bool,
    /// Said by the plugin during the current command.
    notices: Mutex<Vec<String>>,
}

impl Host for AppHost {
    fn project_root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }

    fn trusted(&self) -> bool {
        self.trusted
    }

    fn log(&self, plugin: &str, message: &str) {
        tracing::info!("plugin {plugin} : {message}");
    }

    fn notify(&self, _plugin: &str, message: &str) {
        let mut notices = self.notices.lock().unwrap();
        if notices.len() < 20 {
            notices.push(message.into());
        }
    }

    fn document_text(&self, path: &Path) -> Result<String, String> {
        let core = self.app.state::<Core>();
        let a = core.app.lock().unwrap();
        let w = a.workspace_of(&self.window).and_then(|ws| a.workspace(ws)).ok_or("fenêtre sans projet")?;
        let doc = w.docs.id_for(path).and_then(|id| w.docs.get(id)).ok_or("document non ouvert")?;
        Ok(doc.rope().to_string())
    }

    fn fetch(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        // No redirect followed: the host that was checked is the one reached.
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(std::time::Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let mut request = client.request(method, url);
        // `Host` would name another site than the one that was allowed.
        for (name, value) in headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("host")) {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        // Called from a blocking thread (`plugin_run_command`).
        tauri::async_runtime::block_on(async {
            let mut response = request.send().await.map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let mut out = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                out.extend_from_slice(&chunk);
                if out.len() > 50 << 20 {
                    return Err("réponse trop grosse".into());
                }
            }
            Ok((status, out))
        })
    }

    fn secret(&self, service: &str, name: &str) -> Result<Option<String>, String> {
        crate::secrets::Secrets::system(service, None).get(name)
    }

    fn set_secret(&self, service: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        let secrets = crate::secrets::Secrets::system(service, None);
        match value {
            Some(v) => secrets.set(name, v),
            None => secrets.delete(name),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    id: String,
    name: String,
    version: String,
    publisher: String,
    description: String,
    enabled: bool,
    dev: bool,
    can_roll_back: bool,
    granted: Vec<String>,
    status: Status,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn plugins_list(app: AppHandle) -> Result<Vec<PluginInfo>, String> {
    let store = app_store(&app)?;
    blocking(move || {
        let installed = store.list();
        let manifests: Vec<Manifest> = installed.iter().map(|i| i.manifest.clone()).collect();
        let disabled = installed.iter().filter(|i| !i.enabled).map(|i| i.manifest.id.clone()).collect();
        let status = resolve(&manifests, &disabled, &API_VERSION);
        Ok(installed
            .iter()
            .map(|i| PluginInfo {
                id: i.manifest.id.clone(),
                name: i.manifest.name.clone(),
                version: i.manifest.version.to_string(),
                publisher: i.manifest.publisher.clone(),
                description: i.manifest.description.clone(),
                enabled: i.enabled,
                dev: i.dev,
                can_roll_back: i.can_roll_back,
                granted: i.granted().list(),
                status: status[&i.manifest.id].clone(),
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn plugins_merged(app: AppHandle) -> Result<Merged, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    blocking(move || Ok(merged(&data))).await
}

#[tauri::command]
pub async fn plugin_plan(app: AppHandle, source: PathBuf) -> Result<Plan, String> {
    let store = app_store(&app)?;
    blocking(move || store.plan(&source)).await
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Install { source: PathBuf, accepted: Vec<String> },
    Enable { id: String, enabled: bool },
    Revoke { id: String, permission: String },
    Rollback { id: String },
    Uninstall { id: String },
}

#[tauri::command]
pub async fn plugin_change(app: AppHandle, plugins: State<'_, Plugins>, change: Change) -> Result<(), String> {
    let store = app_store(&app)?;
    // Whatever changes, running instances are dropped: they hold the permissions of before.
    plugins.loaded.lock().unwrap().clear();
    blocking(move || match change {
        Change::Install { source, accepted } => store.install(&source, &accepted),
        Change::Enable { id, enabled } => store.set_enabled(&id, enabled),
        Change::Revoke { id, permission } => store.revoke(&id, &permission),
        Change::Rollback { id } => store.rollback(&id),
        Change::Uninstall { id } => store.uninstall(&id, true),
    })
    .await
}

#[derive(Serialize)]
pub struct CommandResult {
    output: String,
    notices: Vec<String>,
}

fn find(store: &Store, plugin: &str) -> Result<Installed, String> {
    let installed = store.list();
    let id = active(&installed).iter().find(|i| i.manifest.id == plugin).map(|i| i.manifest.id.clone()).ok_or("plugin inactif ou absent")?;
    installed.into_iter().find(|i| i.manifest.id == id).ok_or_else(|| "plugin absent".into())
}

fn window_root(core: &Core, window: &WindowId) -> Result<PathBuf, String> {
    let a = core.app.lock().unwrap();
    a.workspace_of(window).and_then(|ws| a.workspace(ws)).map(|w| w.root.clone()).ok_or_else(|| "fenêtre sans projet".into())
}

/// `file` as a plugin names it: relative to the project, with `/`. Outside the project: not told.
fn relative(root: &Path, file: Option<&str>) -> Option<String> {
    Some(Path::new(file?).strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

/// A command handled by the plugin's WebAssembly; it is given the active `file`.
#[tauri::command]
pub async fn plugin_run_command(app: AppHandle, window: WindowId, plugin: String, command: String, file: Option<String>) -> Result<CommandResult, String> {
    let store = app_store(&app)?;
    let root = window_root(&app.state::<Core>(), &window)?;
    let trusted = crate::project::trusted(&app.state::<Core>(), &root).await;
    let args = serde_json::json!({ "file": relative(&root, file.as_deref()) }).to_string();
    blocking(move || {
        let plugins = app.state::<Plugins>();
        let key = (plugin.clone(), root.clone());
        let cached = plugins.loaded.lock().unwrap().get(&key).cloned();
        let instance = match cached.filter(|i| i.lock().is_ok_and(|g| g.1.trusted == trusted && g.1.window == window)) {
            Some(i) => i,
            None => {
                let installed = find(&store, &plugin)?;
                let wasm = installed.manifest.wasm.as_ref().ok_or("ce plugin n'a pas de code")?;
                let runtime = plugins.runtime.get_or_init(|| Runtime::new().map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)?;
                let host = Arc::new(AppHost { app: app.clone(), window: window.clone(), root, trusted, notices: Mutex::default() });
                let data = store.root().join(&plugin).join("data");
                let loaded = runtime.load(&plugin, &installed.dir.join(wasm), installed.granted(), &data, host.clone()).map_err(|e| e.to_string())?;
                let instance = Arc::new(Mutex::new((loaded, host)));
                plugins.loaded.lock().unwrap().insert(key.clone(), instance.clone());
                instance
            }
        };
        let mut guard = instance.lock().map_err(|_| "plugin arrêté")?;
        let result = guard.0.run_command(&command, &args);
        let notices = std::mem::take(&mut *guard.1.notices.lock().unwrap());
        match result {
            Ok(result) => Ok(CommandResult { output: result?, notices }),
            Err(e) => {
                // A fresh instance next time.
                plugins.loaded.lock().unwrap().remove(&key);
                tracing::warn!("plugin {plugin} : {e}");
                Err(format!("Le plugin {plugin} s'est arrêté ({e})."))
            }
        }
    })
    .await
}

/// A `terminal` command: typed in a new terminal, visible, each argument quoted. `${file}` is the active file.
#[tauri::command]
pub async fn plugin_run_terminal(app: AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, plugin: String, command: String, file: Option<String>) -> Result<(), String> {
    let store = app_store(&app)?;
    let root = window_root(&core, &window)?;
    crate::project::require_trust(&core, &root).await?;
    let argv = blocking(move || {
        let installed = find(&store, &plugin)?;
        let argv = installed.manifest.contributes.commands.iter().find(|c| c.id == command).and_then(|c| c.terminal.clone()).ok_or("commande inconnue")?;
        let program = argv.first().ok_or("commande vide")?;
        if !installed.granted().process.contains(program) {
            return Err(format!("permission retirée : lancer {program}"));
        }
        Ok(argv)
    })
    .await?;
    // The program is a bare name checked by the manifest; the rest is quoted.
    let mut line = argv[0].clone();
    for arg in &argv[1..] {
        let value = arg.replace("${projectRoot}", &root.display().to_string()).replace("${file}", file.as_deref().unwrap_or_default());
        line.push(' ');
        line.push_str(&absinthe_core::process::shell_quote(&value)?);
    }
    let info = crate::terminals::open_in(app.clone(), core, terms, window, Some(root.display().to_string()), false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app, term_id, line).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_is_told_project_relative_paths_only() {
        let root = Path::new("/p");
        assert_eq!(relative(root, Some("/p/src/a.rs")).as_deref(), Some("src/a.rs"));
        assert_eq!(relative(root, Some("/other/a.rs")), None);
    }
}
