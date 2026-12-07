//! The project's environments (« dev », « test »…): which one is active and the variables new terminals get from it.
//! The sets themselves are `absinthe_core::environments` (outside the repository, secrets in the keychain).
use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use absinthe_core::environments::{self as env, Environment};
use absinthe_core::events::CoreEvent;
use absinthe_core::ids::{WindowId, WorkspaceId};
use absinthe_core::terminal::Terminals;
use serde::Serialize;
use tauri::State;

use crate::secrets::Secrets;
use crate::state::Core;

static ACTIVE: LazyLock<Mutex<HashMap<WorkspaceId, String>>> = LazyLock::new(Default::default);

#[derive(Serialize)]
pub struct EnvList {
    environments: Vec<Environment>,
    active: String,
}

fn project(core: &Core, window: &WindowId) -> Result<(WorkspaceId, PathBuf), String> {
    let a = core.app.lock().unwrap();
    let ws = a.workspace_of(window).ok_or(tr!("rs.app.environments.this_window_has_no_project"))?;
    Ok((ws, a.workspace(ws).ok_or(tr!("rs.app.environments.unknown_project"))?.root.clone()))
}

#[tauri::command]
pub async fn env_list(core: State<'_, Core>, window: WindowId) -> Result<EnvList, String> {
    let (ws, root) = project(&core, &window)?;
    let store = core.store.clone();
    let environments = tauri::async_runtime::spawn_blocking(move || env::load(&store, &root)).await.map_err(|e| e.to_string())?;
    let active = ACTIVE.lock().unwrap().get(&ws).filter(|a| environments.iter().any(|e| &e.name == *a)).cloned().unwrap_or_else(|| env::DEV.to_string());
    Ok(EnvList { environments, active })
}

/// Replaces the saved environments (`dev` is the `.env` and is not kept).
#[tauri::command]
pub async fn env_save(core: State<'_, Core>, window: WindowId, environments: Vec<Environment>) -> Result<(), String> {
    let (_, root) = project(&core, &window)?;
    let store = core.store.clone();
    tauri::async_runtime::spawn_blocking(move || env::save(&store, &root, &environments)).await.map_err(|e| e.to_string())?
}

/// New terminals and tasks of the project start with `name`'s variables; the ones already open keep theirs.
#[tauri::command]
pub async fn env_switch(core: State<'_, Core>, terms: State<'_, Terminals>, secrets: State<'_, Arc<Secrets>>, window: WindowId, name: String) -> Result<(), String> {
    let (ws, root) = project(&core, &window)?;
    let (store, s) = (core.store.clone(), secrets.inner().clone());
    let (n, vars) = (name.clone(), tauri::async_runtime::spawn_blocking(move || {
        let all = env::load(&store, &root);
        let chosen = all.iter().find(|e| e.name == name).ok_or_else(|| tr!("rs.app.environments.unknown_environment", name = name))?;
        // `dev` is the `.env` the project's own tooling reads: nothing is added to the shell for it.
        Ok::<_, String>(if chosen.name == env::DEV { Vec::new() } else { env::resolve(chosen, &|r| s.get(r).ok().flatten()) })
    })
    .await
    .map_err(|e| e.to_string())??);
    terms.set_env(ws, vars);
    ACTIVE.lock().unwrap().insert(ws, n.clone());
    core.sink.to_all(CoreEvent::EnvironmentChanged { workspace: ws, name: n });
    Ok(())
}
