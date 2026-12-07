//! The plugins in the application: the store in `<data>/plugins`, their sources, their commands, panels and events,
//! and what their WebAssembly may reach.
use absinthe_i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use absinthe_core::ids::WindowId;
use absinthe_core::registry::PanelKind;
use absinthe_core::terminal::Terminals;
use absinthe_plugins::contributions::{Merged, Problem, merge};
use absinthe_plugins::host::{Host, Plugin, PluginError, Runtime, TextEdit};
use absinthe_plugins::index::{self, Index};
use absinthe_plugins::manifest::{API_VERSION, Manifest, is_id, is_inside};
use absinthe_plugins::resolve::{Status, resolve};
use absinthe_plugins::store::{Installed, Plan, Store};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::state::Core;

type Instance = Arc<Mutex<(Plugin, Arc<AppHost>)>>;
/// The window that was asked, and where its answer goes.
type Asked = (String, SyncSender<Option<u32>>);

#[derive(Default)]
pub struct Plugins {
    /// Created at the first call that needs WebAssembly.
    runtime: OnceLock<Result<Runtime, String>>,
    /// One instance per plugin and window; cleared by any change to the installed plugins.
    loaded: Mutex<HashMap<(String, String), Instance>>,
    /// Stopped by a failure: not loaded again before « Réactiver » or the next start.
    failed: Mutex<BTreeMap<String, String>>,
    /// `pick` calls waiting for the user.
    picks: Mutex<HashMap<u64, Asked>>,
    next_pick: AtomicU64,
}

impl Plugins {
    /// Its instances end, and the choices it was asked are answered by nobody: their plugins go on.
    pub fn window_gone(&self, window: &str) {
        self.picks.lock().unwrap().retain(|_, (w, _)| w != window);
        self.loaded.lock().unwrap().retain(|(_, w), _| w != window);
    }
}

/// One line per installed plugin, for the diagnostic bundle.
pub fn summary(app: &AppHandle) -> String {
    let Ok(store) = app_store(app) else { return String::new() };
    let installed = store.list();
    let status = statuses(&installed, None);
    let failed = app.state::<Plugins>().failed.lock().unwrap().clone();
    installed
        .iter()
        .map(|i| {
            let id = &i.manifest.id;
            format!("{id} {} : {:?}{}\n", i.manifest.version, status.get(id), failed.get(id).map(|f| tr!("rs.app.plugins.stopped", f = f)).unwrap_or_default())
        })
        .collect()
}

#[tauri::command]
pub async fn plugin_log(app: AppHandle, id: String) -> Result<String, String> {
    let store = app_store(&app)?;
    blocking(move || {
        // Only an installed id names a folder.
        let id = store.list().into_iter().map(|i| i.manifest.id).find(|i| *i == id).ok_or(tr!("rs.app.plugins.plugin_not_installed"))?;
        Ok(std::fs::read_to_string(store.root().join(id).join("data").join("plugin.log")).unwrap_or_default())
    })
    .await
}

pub fn store(data: &Path) -> Store {
    Store::new(data.join("plugins"))
}

fn app_store(app: &AppHandle) -> Result<Store, String> {
    Ok(store(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

fn statuses(installed: &[Installed], project: Option<&str>) -> BTreeMap<String, Status> {
    let manifests: Vec<Manifest> = installed.iter().map(|i| i.manifest.clone()).collect();
    let disabled = installed.iter().filter(|i| !i.enabled_for(project)).map(|i| i.manifest.id.clone()).collect();
    resolve(&manifests, &disabled, &API_VERSION)
}

fn active(installed: Vec<Installed>, project: Option<&str>) -> Vec<Installed> {
    let status = statuses(&installed, project);
    installed.into_iter().filter(|i| status.get(&i.manifest.id) == Some(&Status::Active)).collect()
}

/// Ids the IDE already has: what a plugin declares under them is not used, and Réglages › Plugins says so.
fn report_taken(merged: &mut Merged) {
    let builtin = absinthe_lsp::config::Registry::load(None).0;
    for file in &merged.languages {
        for what in builtin.taken(&file.item) {
            merged.problems.push(Problem { plugin: file.plugin.clone(), message: tr!("rs.app.plugins.already_provided_by_absinthe_ignored", what = what) });
        }
    }
}

fn merge_active(active: &[Installed]) -> Merged {
    // With what the user granted, not what is asked: a revoked program starts no server.
    let effective: Vec<(Manifest, &Path)> = active.iter().map(|i| (i.effective(), i.dir.as_path())).collect();
    let mut merged = merge(&effective.iter().map(|(m, dir)| (m, *dir)).collect::<Vec<_>>());
    report_taken(&mut merged);
    merged
}

/// What the plugins active everywhere declare (read when the language registry is created).
pub fn merged(data: &Path) -> Merged {
    merge_active(&active(store(data).list(), None))
}

fn window_root(app: &AppHandle, window: &WindowId) -> Option<PathBuf> {
    let core = app.state::<Core>();
    let a = core.app.lock().unwrap();
    a.workspace_of(window).and_then(|ws| a.workspace(ws)).map(|w| w.root.clone())
}

fn project_key(root: Option<&Path>) -> Option<String> {
    root.map(|r| r.display().to_string())
}

/// `file` as a plugin names it: relative to the project, with `/`. Outside the project: not told.
fn relative(root: &Path, file: Option<&str>) -> Option<String> {
    Some(Path::new(file?).strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// What a plugin asks the window to do.
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Action {
    Notice { plugin: String, message: String },
    Edit { path: String, edits: Vec<Edit> },
    Panel { plugin: String, panel: String, message: String },
    Pick { id: u64, plugin: String, title: String, items: Vec<String> },
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Edit {
    start_line: u32,
    start_character: u32,
    end_line: u32,
    end_character: u32,
    text: String,
}

#[derive(Default, Clone)]
struct Context {
    file: Option<String>,
    selection: Option<String>,
}

struct AppHost {
    app: AppHandle,
    window: WindowId,
    root: PathBuf,
    trusted: bool,
    /// The active document and selection of the current call.
    context: Mutex<Context>,
}

impl AppHost {
    fn emit(&self, action: Action) {
        let _ = self.app.emit_to(self.window.0.as_str(), "plugin-action", action);
    }

    fn document(&self, path: &Path) -> Result<String, String> {
        let core = self.app.state::<Core>();
        let a = core.app.lock().unwrap();
        let w = a.workspace_of(&self.window).and_then(|ws| a.workspace(ws)).ok_or(tr!("rs.app.plugins.window_without_a_project"))?;
        let doc = w.docs.id_for(path).and_then(|id| w.docs.get(id)).ok_or(tr!("rs.plugins.document_not_open"))?;
        Ok(doc.rope().to_string())
    }
}

/// `argv` typed in a new, visible terminal: `argv[0]` is a bare program name, the rest is quoted.
async fn terminal(app: AppHandle, window: WindowId, root: PathBuf, argv: Vec<String>) -> Result<(), String> {
    if absinthe_core::host::split_virtual(&root).is_some() {
        return Err(tr!("rs.app.plugins.plugin_programs_are_not_run").into());
    }
    // PowerShell 5.1 does not escape `"` when it passes an argument to a program: it would split it.
    if cfg!(windows) && argv.iter().skip(1).any(|a| a.contains('"')) {
        return Err(tr!("rs.app.plugins.an_argument_contains_a_quote").into());
    }
    let mut line = argv.first().ok_or(tr!("rs.app.plugins.empty_command"))?.clone();
    for arg in &argv[1..] {
        line.push(' ');
        line.push_str(&absinthe_core::process::shell_quote(arg)?);
    }
    let info = crate::terminals::open_in(app.clone(), app.state::<Core>(), app.state::<Terminals>(), window, Some(root.display().to_string()), false).await?;
    if let PanelKind::Terminal { term_id } = info.kind {
        crate::terminals::type_when_ready(app.clone(), term_id, line).await?;
    }
    Ok(())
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

    fn notify(&self, plugin: &str, message: &str) {
        self.emit(Action::Notice { plugin: plugin.into(), message: message.into() });
    }

    fn document_text(&self, path: &Path) -> Result<String, String> {
        self.document(path)
    }

    fn active_document(&self) -> Option<String> {
        self.context.lock().unwrap().file.clone()
    }

    fn selection(&self) -> Option<String> {
        self.context.lock().unwrap().selection.clone()
    }

    fn apply_edits(&self, path: &str, edits: Vec<TextEdit>) -> Result<(), String> {
        // Only an open document: the window applies the change as a local, undoable one.
        self.document(&self.root.join(path))?;
        let edits = edits.into_iter().map(|e| Edit { start_line: e.start_line, start_character: e.start_character, end_line: e.end_line, end_character: e.end_character, text: e.text }).collect();
        self.emit(Action::Edit { path: path.into(), edits });
        Ok(())
    }

    fn open_terminal(&self, program: &str, args: &[String]) -> Result<(), String> {
        let argv: Vec<String> = std::iter::once(program.to_string()).chain(args.iter().cloned()).collect();
        let (app, window, root) = (self.app.clone(), self.window.clone(), self.root.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(e) = terminal(app, window, root, argv).await {
                tracing::warn!("terminal d'un plugin : {e}");
            }
        });
        Ok(())
    }

    fn pick(&self, plugin: &str, title: &str, items: &[String]) -> Option<u32> {
        self.app.get_webview_window(&self.window.0)?;
        let plugins = self.app.state::<Plugins>();
        let id = plugins.next_pick.fetch_add(1, Ordering::Relaxed);
        let (answer, wait) = std::sync::mpsc::sync_channel(1);
        plugins.picks.lock().unwrap().insert(id, (self.window.0.clone(), answer));
        self.emit(Action::Pick { id, plugin: plugin.into(), title: title.into(), items: items.to_vec() });
        let chosen = wait.recv_timeout(Duration::from_secs(300)).ok().flatten();
        plugins.picks.lock().unwrap().remove(&id);
        chosen
    }

    fn post_to_panel(&self, plugin: &str, panel: &str, message: &str) {
        self.emit(Action::Panel { plugin: plugin.into(), panel: panel.into(), message: message.into() });
    }

    fn fetch(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        // No redirect followed: the host that was checked is the one reached.
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let mut request = client.request(method, url);
        // `Host` would name another site than the one that was allowed.
        for (name, value) in headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("host")) {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        // Called from a blocking thread.
        tauri::async_runtime::block_on(read(request))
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

async fn read(request: reqwest::RequestBuilder) -> Result<(u16, Vec<u8>), String> {
    let mut response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        out.extend_from_slice(&chunk);
        if out.len() > 50 << 20 {
            return Err(tr!("rs.app.plugins.answer_too_large").into());
        }
    }
    Ok((status, out))
}

/// An index or a package: HTTPS (or this machine, to try an index), following the redirects of a download host.
async fn download(url: &str) -> Result<Vec<u8>, String> {
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:");
    if !(url.starts_with("https://") || local) {
        return Err(tr!("rs.app.plugins.address_refused_https_expected", url = url));
    }
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 5 || (!local && attempt.url().scheme() != "https") { attempt.error(tr!("rs.app.plugins.redirect_refused")) } else { attempt.follow() }
    });
    let client = reqwest::Client::builder().redirect(policy).timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    match read(client.get(url)).await? {
        (200, body) => Ok(body),
        (status, _) => Err(tr!("rs.app.plugins.answer", url = url, status = status)),
    }
}

// ---- Indexes -------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct IndexSource {
    url: String,
    /// The index's minisign public key.
    key: String,
}

fn indexes_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("plugin-indexes.json"))
}

fn index_sources(app: &AppHandle) -> Result<Vec<IndexSource>, String> {
    match std::fs::read(indexes_file(app)?) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("plugin-indexes.json : {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

async fn read_index(source: &IndexSource) -> Result<Index, String> {
    let json = download(&source.url).await?;
    let signature = download(&format!("{}.minisig", source.url)).await?;
    index::verify(&json, &String::from_utf8_lossy(&signature), &source.key)
}

#[tauri::command]
pub async fn plugin_indexes(app: AppHandle) -> Result<Vec<IndexSource>, String> {
    index_sources(&app)
}

#[tauri::command]
pub async fn plugin_indexes_set(app: AppHandle, indexes: Vec<IndexSource>) -> Result<(), String> {
    let file = indexes_file(&app)?;
    std::fs::create_dir_all(file.parent().ok_or(tr!("rs.app.plugins.configuration_folder"))?).map_err(|e| e.to_string())?;
    std::fs::write(file, serde_json::to_vec_pretty(&indexes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Entry {
    index: String,
    id: String,
    name: String,
    description: String,
    publisher: String,
    version: String,
    installed: Option<String>,
}

#[derive(Serialize)]
pub struct Browse {
    entries: Vec<Entry>,
    updates: Vec<(String, index::Update)>,
    errors: Vec<String>,
}

impl Browse {
    pub fn updates(&self) -> usize {
        self.updates.len()
    }
}

/// Reads every index: what can be installed or updated. Versions an index withdrew are turned off.
#[tauri::command]
pub async fn plugins_browse(app: AppHandle) -> Result<Browse, String> {
    let store = app_store(&app)?;
    let mut out = Browse { entries: Vec::new(), updates: Vec::new(), errors: Vec::new() };
    for source in index_sources(&app)? {
        let all = match read_index(&source).await {
            Ok(all) => all,
            Err(e) => {
                out.errors.push(format!("{} : {e}", source.url));
                continue;
            }
        };
        let installed = store.list();
        for (id, reason) in all.revoked(&installed) {
            store.set_revoked(&id, Some(reason))?;
            app.state::<Plugins>().loaded.lock().unwrap().clear();
            let _ = app.emit("plugins-changed", ());
        }
        out.updates.extend(all.updates(&installed).into_iter().map(|u| (source.url.clone(), u)));
        for p in &all.plugins {
            if let Some(best) = p.best(&semver::VersionReq::STAR) {
                out.entries.push(Entry {
                    index: source.url.clone(),
                    id: p.id.clone(),
                    name: p.name.clone(),
                    description: p.description.clone(),
                    publisher: p.publisher.clone(),
                    version: best.version.to_string(),
                    installed: installed.iter().find(|i| i.manifest.id == p.id).map(|i| i.manifest.version.to_string()),
                });
            }
        }
    }
    Ok(out)
}

// ---- Installed -----------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    id: String,
    name: String,
    version: String,
    publisher: String,
    description: String,
    enabled: bool,
    enabled_here: bool,
    dev: bool,
    can_roll_back: bool,
    origin: Option<String>,
    revoked: Option<String>,
    failed: Option<String>,
    granted: Vec<String>,
    status: Status,
}

#[tauri::command]
pub async fn plugins_list(app: AppHandle, window: WindowId) -> Result<Vec<PluginInfo>, String> {
    let store = app_store(&app)?;
    let project = project_key(window_root(&app, &window).as_deref());
    let failed = app.state::<Plugins>().failed.lock().unwrap().clone();
    blocking(move || {
        let installed = store.list();
        let status = statuses(&installed, project.as_deref());
        Ok(installed
            .iter()
            .map(|i| PluginInfo {
                id: i.manifest.id.clone(),
                name: i.manifest.name.clone(),
                version: i.manifest.version.to_string(),
                publisher: i.manifest.publisher.clone(),
                description: i.manifest.description.clone(),
                enabled: i.enabled,
                enabled_here: project.as_ref().is_none_or(|p| !i.disabled_in.contains(p)),
                dev: i.dev,
                can_roll_back: i.can_roll_back,
                origin: i.origin.clone(),
                revoked: i.revoked.clone(),
                failed: failed.get(&i.manifest.id).cloned(),
                granted: i.granted().list(),
                status: status[&i.manifest.id].clone(),
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn plugins_merged(app: AppHandle, window: Option<WindowId>) -> Result<Merged, String> {
    let store = app_store(&app)?;
    let project = project_key(window.and_then(|w| window_root(&app, &w)).as_deref());
    blocking(move || Ok(merge_active(&active(store.list(), project.as_deref())))).await
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Source {
    Path { path: PathBuf },
    Git { url: String },
    Index { index: String, id: String },
}

#[derive(Serialize)]
pub struct Planned {
    /// What to install: a folder, or the downloaded package.
    source: PathBuf,
    origin: Option<String>,
    plan: Plan,
}

/// Downloads what is needed and says what installing it would do, dependencies first.
#[tauri::command]
pub async fn plugin_plan(app: AppHandle, source: Source) -> Result<Vec<Planned>, String> {
    let store = app_store(&app)?;
    match source {
        Source::Path { path } => blocking(move || Ok(vec![Planned { plan: store.plan(&path)?, source: path, origin: None }])).await,
        Source::Git { url } => {
            blocking(move || {
                let package = store.download_git(&url)?;
                Ok(vec![Planned { plan: store.plan(&package)?, source: package, origin: Some(format!("git:{url}")) }])
            })
            .await
        }
        Source::Index { index: url, id } => {
            let from = index_sources(&app)?.into_iter().find(|s| s.url == url).ok_or(tr!("rs.app.plugins.unknown_index"))?;
            let all = read_index(&from).await?;
            let installed = store.list();
            let mut out = Vec::new();
            for (id, version) in all.install_order(&id)? {
                if installed.iter().any(|i| i.manifest.id == id && i.manifest.version >= version.version) {
                    continue;
                }
                // The id comes from the index: only what a manifest accepts becomes a file name.
                if !is_id(&id) {
                    return Err(tr!("rs.app.plugins.invalid_identifier", id = id));
                }
                let data = download(&version.url).await?;
                index::check(&data, &version.sha256)?;
                std::fs::create_dir_all(store.root()).map_err(|e| e.to_string())?;
                let package = store.download_path();
                std::fs::write(&package, data).map_err(|e| e.to_string())?;
                let plan = store.plan(&package)?;
                if plan.id != id {
                    return Err(tr!("rs.app.plugins.the_package_is_not_the").into());
                }
                out.push(Planned { plan, source: package, origin: Some(url.clone()) });
            }
            Ok(out)
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Install { source: PathBuf, accepted: Vec<String>, origin: Option<String> },
    Enable { id: String, enabled: bool },
    EnableHere { id: String, enabled: bool },
    Revoke { id: String, permission: String },
    Rollback { id: String },
    Uninstall { id: String },
    Retry { id: String },
}

#[tauri::command]
pub async fn plugin_change(app: AppHandle, window: WindowId, change: Change) -> Result<(), String> {
    let store = app_store(&app)?;
    let project = project_key(window_root(&app, &window).as_deref());
    // Whatever changes, running instances are dropped: they hold the permissions of before.
    {
        let plugins = app.state::<Plugins>();
        plugins.loaded.lock().unwrap().clear();
        if let Change::Retry { id } = &change {
            plugins.failed.lock().unwrap().remove(id);
        }
        if let Change::Install { source, .. } = &change
            && let Ok(plan) = store.plan(source)
        {
            plugins.failed.lock().unwrap().remove(&plan.id);
        }
    }
    blocking(move || match change {
        Change::Install { source, accepted, origin } => {
            let id = store.plan(&source)?.id;
            store.install(&source, &accepted)?;
            if source.starts_with(store.root()) && source.extension().is_some_and(|e| e == "absplugin") {
                let _ = std::fs::remove_file(&source);
            }
            store.set_origin(&id, origin)
        }
        Change::Enable { id, enabled } => store.set_enabled(&id, enabled),
        Change::EnableHere { id, enabled } => store.set_enabled_in(&id, project.as_deref().ok_or(tr!("rs.app.plugins.no_project"))?, enabled),
        Change::Revoke { id, permission } => store.revoke(&id, &permission),
        Change::Rollback { id } => store.rollback(&id),
        Change::Uninstall { id } => store.uninstall(&id, true),
        Change::Retry { .. } => Ok(()),
    })
    .await?;
    // Again: a call made during the change may have loaded the permissions of before.
    app.state::<Plugins>().loaded.lock().unwrap().clear();
    // Every window reads the contributions again.
    app.emit("plugins-changed", ()).map_err(|e| e.to_string())
}

// ---- Running -------------------------------------------------------------------------------------

/// Loads (or reuses) `plugin`'s code for `window` and runs `call` on it.
fn with_plugin<T>(app: &AppHandle, window: &WindowId, plugin: &str, trusted: bool, context: Context, call: impl FnOnce(&mut Plugin) -> Result<T, PluginError>) -> Result<T, String> {
    let plugins = app.state::<Plugins>();
    if let Some(why) = plugins.failed.lock().unwrap().get(plugin) {
        return Err(tr!("rs.app.plugins.the_plugin_is_stopped_re", plugin = plugin, why = why));
    }
    let root = window_root(app, window).ok_or(tr!("rs.app.plugins.window_without_a_project"))?;
    let key = (plugin.to_string(), window.0.clone());
    let cached = plugins.loaded.lock().unwrap().get(&key).cloned();
    let instance = match cached.filter(|i| i.lock().is_ok_and(|g| g.1.trusted == trusted && g.1.root == root)) {
        Some(i) => i,
        None => {
            let store = app_store(app)?;
            let project = project_key(Some(&root));
            let installed = active(store.list(), project.as_deref()).into_iter().find(|i| i.manifest.id == plugin).ok_or(tr!("rs.app.plugins.plugin_inactive_or_absent"))?;
            let wasm = installed.manifest.wasm.as_ref().ok_or(tr!("rs.app.plugins.this_plugin_has_no_code"))?;
            let cache = app.path().app_cache_dir().ok().map(|d| d.join("plugin-code"));
            // Without its cache (folder not writable), the code is compiled at each start.
            let runtime = plugins.runtime.get_or_init(|| cache.and_then(|c| Runtime::cached(&c).ok()).map_or_else(Runtime::new, Ok).map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)?;
            let host = Arc::new(AppHost { app: app.clone(), window: window.clone(), root, trusted, context: Mutex::new(context.clone()) });
            let data = store.root().join(plugin).join("data");
            let loaded = runtime.load(plugin, &installed.dir.join(wasm), installed.granted(), &data, host.clone()).map_err(|e| e.to_string())?;
            let instance = Arc::new(Mutex::new((loaded, host)));
            plugins.loaded.lock().unwrap().insert(key.clone(), instance.clone());
            instance
        }
    };
    let mut guard = instance.lock().map_err(|_| tr!("rs.app.plugins.plugin_stopped"))?;
    *guard.1.context.lock().unwrap() = context;
    call(&mut guard.0).map_err(|e| {
        tracing::warn!("plugin {plugin} : {e}");
        plugins.loaded.lock().unwrap().remove(&key);
        plugins.failed.lock().unwrap().insert(plugin.into(), e.to_string());
        let message = tr!("rs.app.plugins.the_plugin_stopped", plugin = plugin, e = e);
        if let Ok(store) = app_store(app) {
            absinthe_plugins::host::append_log(&store.root().join(plugin).join("data"), &message);
        }
        guard.1.emit(Action::Notice { plugin: plugin.into(), message: message.clone() });
        message
    })
}

async fn trusted(app: &AppHandle, window: &WindowId) -> bool {
    match window_root(app, window) {
        Some(root) => crate::project::trusted(&app.state::<Core>(), &root).await,
        None => false,
    }
}

/// A command handled by the plugin's WebAssembly; it is given the active `file` and the selection.
#[tauri::command]
pub async fn plugin_run_command(app: AppHandle, window: WindowId, plugin: String, command: String, file: Option<String>, selection: Option<String>) -> Result<String, String> {
    let trusted = trusted(&app, &window).await;
    let file = window_root(&app, &window).and_then(|root| relative(&root, file.as_deref()));
    let args = serde_json::json!({ "file": file, "selection": selection }).to_string();
    blocking(move || with_plugin(&app, &window, &plugin, trusted, Context { file, selection }, |p| p.run_command(&command, &args))?).await
}

#[tauri::command]
pub async fn plugin_panel_message(app: AppHandle, window: WindowId, plugin: String, panel: String, message: String) -> Result<Option<String>, String> {
    if message.len() > 1 << 20 {
        return Err(tr!("rs.app.plugins.message_too_large").into());
    }
    let trusted = trusted(&app, &window).await;
    blocking(move || {
        // A panel without code is a static page: nobody answers.
        if !app_store(&app)?.list().iter().any(|i| i.manifest.id == plugin && i.manifest.wasm.is_some()) {
            return Ok(None);
        }
        with_plugin(&app, &window, &plugin, trusted, Context::default(), |p| p.panel_message(&panel, &message))
    })
    .await
}

/// A document was opened or saved: told to the plugins whose `activation` asks for it.
#[tauri::command]
pub async fn plugin_event(app: AppHandle, window: WindowId, event: String, file: String, language: Option<String>) -> Result<(), String> {
    if !["document-opened", "document-saved"].contains(&event.as_str()) {
        return Err(tr!("rs.app.plugins.unknown_event").into());
    }
    let Some(root) = window_root(&app, &window) else { return Ok(()) };
    let Some(file) = relative(&root, Some(&file)) else { return Ok(()) };
    let trusted = trusted(&app, &window).await;
    blocking(move || {
        let project = project_key(Some(&root));
        for i in active(app_store(&app)?.list(), project.as_deref()) {
            if i.manifest.wants_event(language.as_deref(), &file) {
                let context = Context { file: Some(file.clone()), selection: None };
                // A failure is logged and shown by `with_plugin`.
                let _ = with_plugin(&app, &window, &i.manifest.id, trusted, context, |p| p.on_event(&event, &file));
            }
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn plugin_pick_answer(plugins: State<'_, Plugins>, id: u64, choice: Option<u32>) -> Result<(), String> {
    if let Some((_, answer)) = plugins.picks.lock().unwrap().remove(&id) {
        let _ = answer.send(choice);
    }
    Ok(())
}

/// A `terminal` command: `${file}`, `${projectRoot}` and `${selection}` are each one argument.
#[tauri::command]
pub async fn plugin_run_terminal(app: AppHandle, window: WindowId, plugin: String, command: String, file: Option<String>, selection: Option<String>) -> Result<(), String> {
    let store = app_store(&app)?;
    let root = window_root(&app, &window).ok_or(tr!("rs.app.plugins.window_without_a_project"))?;
    crate::project::require_trust(&app.state::<Core>(), &root).await?;
    let project = project_key(Some(&root));
    let argv = blocking(move || {
        let installed = active(store.list(), project.as_deref()).into_iter().find(|i| i.manifest.id == plugin).ok_or(tr!("rs.app.plugins.plugin_inactive_or_absent"))?;
        let argv = installed.manifest.contributes.commands.iter().find(|c| c.id == command).and_then(|c| c.terminal.clone()).ok_or(tr!("rs.app.plugins.unknown_command"))?;
        let program = argv.first().ok_or(tr!("rs.app.plugins.empty_command"))?;
        if !installed.granted().process.contains(program) {
            return Err(tr!("rs.app.plugins.permission_removed_run", program = program));
        }
        Ok(argv)
    })
    .await?;
    let values = [("${projectRoot}", root.display().to_string()), ("${file}", file.unwrap_or_default()), ("${selection}", selection.unwrap_or_default())];
    let argv = argv.into_iter().map(|a| values.iter().fold(a, |a, (name, value)| a.replace(name, value))).collect();
    terminal(app, window, root, argv).await
}

// ---- Panels --------------------------------------------------------------------------------------

const KIT_JS: &str = include_str!("../resources/plugin-kit/kit.js");
const KIT_CSS: &str = include_str!("../resources/plugin-kit/kit.css");

/// No network from a panel, nothing but its own files: the network goes through the plugin's WebAssembly.
/// The policy of one plugin's pages: its own files and nothing else, shown by the IDE only.
fn csp(plugin: &str) -> String {
    let own = if !plugin.is_empty() && plugin.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
        format!("http://absinthe-plugin.localhost/{plugin}/ absinthe-plugin://localhost/{plugin}/")
    } else {
        "'none'".into()
    };
    format!(
        "default-src 'none'; script-src {own}; style-src {own} 'unsafe-inline'; img-src {own} data:; font-src {own}; \
connect-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors http://tauri.localhost https://tauri.localhost tauri://localhost http://localhost:*"
    )
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// `/<plugin>/<file>`: a file of an installed plugin that declares panels, or the kit.
fn panel_file(store: &Store, url_path: &str) -> Option<(&'static str, Vec<u8>)> {
    let (plugin, file) = url_path.trim_start_matches('/').split_once('/')?;
    match file {
        "_absinthe/kit.js" => return Some(("text/javascript", KIT_JS.into())),
        "_absinthe/kit.css" => return Some(("text/css", KIT_CSS.into())),
        _ => {}
    }
    if !is_inside(file) || file.contains('%') {
        return None;
    }
    let installed = active(store.list(), None).into_iter().find(|i| i.manifest.id == plugin && !i.manifest.contributes.panels.is_empty())?;
    let real = installed.dir.join(file).canonicalize().ok()?;
    if !real.starts_with(installed.dir.canonicalize().ok()?) {
        return None;
    }
    Some((mime(file), std::fs::read(real).ok()?))
}

pub fn serve_panel(app: &AppHandle, url_path: &str) -> tauri::http::Response<Vec<u8>> {
    let found = app_store(app).ok().and_then(|store| panel_file(&store, url_path));
    let (status, kind, body) = found.map_or((404, "text/plain", Vec::new()), |(kind, body)| (200, kind, body));
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", kind)
        .header("Content-Security-Policy", csp(url_path.trim_start_matches('/').split('/').next().unwrap_or_default()))
        .header("X-Content-Type-Options", "nosniff")
        // The sandboxed page has an opaque origin: module scripts and fonts need this to load.
        .header("Access-Control-Allow-Origin", "*")
        .body(body)
        .expect("fixed headers")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_loads_its_own_files_only() {
        let policy = csp("a.b");
        assert!(policy.contains("script-src http://absinthe-plugin.localhost/a.b/ absinthe-plugin://localhost/a.b/;"), "{policy}");
        assert!(policy.contains("frame-ancestors http://tauri.localhost"), "{policy}");
        assert!(csp("a b;script-src *").contains("script-src 'none';"), "a name from the address never writes the policy");
    }

    #[test]
    fn closing_a_window_ends_the_choices_it_was_asked() {
        let plugins = Plugins::default();
        let (answer, wait) = std::sync::mpsc::sync_channel(1);
        plugins.picks.lock().unwrap().insert(1, ("w1".into(), answer));
        plugins.window_gone("w1");
        assert!(wait.recv_timeout(Duration::from_secs(1)).is_err_and(|e| e == std::sync::mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn a_plugin_is_told_project_relative_paths_only() {
        let root = Path::new("/p");
        assert_eq!(relative(root, Some("/p/src/a.rs")).as_deref(), Some("src/a.rs"));
        assert_eq!(relative(root, Some("/other/a.rs")), None);
    }

    /// Verified live: this is what stops a panel from navigating itself to the network (and its panels' CSP from the IPC).
    #[test]
    fn the_window_lets_a_frame_go_nowhere_but_the_plugin_scheme() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let csp = conf["app"]["security"]["csp"].as_str().unwrap();
        assert!(csp.split(';').any(|d| d.trim() == "frame-src http://absinthe-plugin.localhost absinthe-plugin:"), "{csp}");
        assert!(super::csp("a.b").contains("connect-src 'none'") && super::csp("a.b").contains("form-action 'none'"));
    }

    #[test]
    fn a_panel_reads_only_its_own_plugin() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("dev");
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(dir.join("absinthe-plugin.toml"), "id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n[contributes]\npanels=[{id=\"v\",title=\"V\",entry=\"ui/index.html\"}]\n").unwrap();
        std::fs::write(dir.join("ui/index.html"), "<p>ok</p>").unwrap();
        std::fs::write(t.path().join("secret.txt"), "s").unwrap();
        let store = Store::new(t.path().join("plugins"));
        store.install(&dir, &[]).unwrap();
        assert_eq!(panel_file(&store, "/a.b/ui/index.html").unwrap().1, b"<p>ok</p>");
        assert!(panel_file(&store, "/a.b/_absinthe/kit.js").is_some());
        for bad in ["/a.b/../secret.txt", "/a.b/ui/%2e%2e/%2e%2e/secret.txt", "/other.x/ui/index.html", "/a.b/missing"] {
            assert!(panel_file(&store, bad).is_none(), "{bad}");
        }
    }
}
