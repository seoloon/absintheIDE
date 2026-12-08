use absinthe_i18n::tr;
mod agents;
mod cargo;
mod chrome;
mod debug;
mod deps;
mod db;
mod docker;
mod environments;
mod documents;
mod git;
mod lsp;
mod palette;
mod perf;
mod project;
mod projects;
mod quit;
mod search;
mod secrets;
mod settings;
mod ssh;
mod state;
mod status;
mod term_complete;
mod terminals;
mod update;
mod logs;
mod plugins;
mod diagnostics;
mod watcher;
mod windows;

use std::path::Path;

use absinthe_core::app::{quits_when_no_window, Platform};
use absinthe_core::ids::{TermId, WindowId, WorkspaceId};
use absinthe_core::registry::{PanelInfo, PanelKind};
use absinthe_core::terminal::Terminals;
use tauri::{AppHandle, Manager};

use state::Core;

/// What closing projects `wss` would lose: (modified documents, terminals with a running process, Cargo runs,
/// debugging sessions and agent sessions in a turn).
/// Names are prefixed with the project when there are several. The process table is read once, in a
/// blocking task, with no Core lock held.
pub(crate) async fn close_check(app: &AppHandle, wss: &[WorkspaceId]) -> (Vec<String>, Vec<String>) {
    let core = app.state::<Core>();
    let (dirty, terms, mut cargo, roots) = {
        let a = core.app.lock().unwrap();
        let (mut dirty, mut terms, mut cargo) = (Vec::new(), Vec::new(), Vec::new());
        let roots: Vec<std::path::PathBuf> = wss.iter().filter_map(|ws| a.workspace(*ws)).map(|w| w.root.clone()).collect();
        for w in wss.iter().filter_map(|ws| a.workspace(*ws)) {
            let prefix = if wss.len() > 1 { format!("{} : ", w.name) } else { String::new() };
            cargo.push((w.id, prefix.clone()));
            dirty.extend(
                w.docs
                    .iter()
                    .filter(|d| d.is_dirty())
                    .map(|d| format!("{prefix}{}", d.path.strip_prefix(&w.root).unwrap_or(&d.path).display())),
            );
            terms.extend(w.registry.panels().filter_map(|(p, _)| match p.kind {
                PanelKind::Terminal { term_id } => Some((term_id, format!("{prefix}{}", p.title))),
                _ => None,
            }));
        }
        (dirty, terms, cargo, roots)
    };
    // A Cargo run is listed like a terminal's process (« cargo build »), and so is a debugging session (« Débogage :
    // demo »: closing the project stops it); looked up once the project lock is released.
    let sessions = core.dap.sessions();
    let cargo: Vec<String> = cargo
        .drain(..)
        .flat_map(|(ws, prefix)| {
            let debug = sessions.iter().filter(|s| s.workspace == ws && s.parent.is_none()).map(|s| tr!("rs.app.app.debugging", a0 = s.name));
            cargo::running(&core, ws).into_iter().chain(debug).map(|c| format!("{prefix}{c}")).collect::<Vec<_>>()
        })
        .collect();
    // Closing the project (or the IDE) stops its agents; a session in a turn is named.
    let temporary = db::temporary_names(&core, &roots).await;
    let cargo: Vec<String> = cargo.into_iter().chain(agents::running(app, roots).await).chain(temporary).collect();
    if terms.is_empty() {
        return (dirty, cargo);
    }
    let (handle, ids): (AppHandle, Vec<TermId>) = (app.clone(), terms.iter().map(|(id, _)| *id).collect());
    let busy = tauri::async_runtime::spawn_blocking(move || handle.state::<Terminals>().running_children(&ids)).await.unwrap_or_default();
    (dirty, terms.into_iter().filter(|(id, _)| busy.contains(id)).map(|(_, t)| t).chain(cargo).collect())
}

/// A panel left the project for good (tab closed or project closed): release what it owns.
pub(crate) fn on_panel_closed(app: &AppHandle, ws: WorkspaceId, panel: PanelInfo) {
    if let PanelKind::Terminal { term_id } = panel.kind {
        // Killing the PTY can block (ClosePseudoConsole): never on the caller's thread.
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || app.state::<absinthe_core::terminal::Terminals>().kill(term_id));
    }
    // The document lives as long as one editor (or diff) shows it.
    for doc in panel.kind.docs() {
        documents::release_doc(&app.state::<Core>(), ws, doc);
    }
}

/// Re-opens a saved editor panel. Documents arrive in Task 7.
pub(crate) async fn restore_editor(app: &AppHandle, ws: WorkspaceId, path: &Path) -> Option<PanelKind> {
    let doc = documents::open_doc(&app.state::<Core>(), ws, path).await.ok()?;
    Some(PanelKind::Editor { doc, path: path.display().to_string() })
}

/// Re-opens a saved Markdown preview.
pub(crate) async fn restore_preview(app: &AppHandle, ws: WorkspaceId, path: &Path) -> Option<PanelKind> {
    let doc = documents::open_doc(&app.state::<Core>(), ws, path).await.ok()?;
    Some(PanelKind::MarkdownPreview { doc, path: path.display().to_string() })
}

/// Re-creates a saved terminal panel with a fresh shell; and its tab's title.
pub(crate) fn restore_terminal(app: &AppHandle, ws: WorkspaceId, root: &Path) -> Option<(PanelKind, String)> {
    let (term_id, title) = terminals::spawn_shell(&app.state::<Core>(), &app.state::<Terminals>(), ws, root, true).ok()?;
    Some((PanelKind::Terminal { term_id }, title))
}

/// An app opened from the Finder only gets `/usr/bin:/bin:…`: rustc, node, git… of the user are in their shell's `PATH`.
fn adopt_login_path() {
    use std::process::{Command, Stdio};
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // `-i`: .zshrc too (nvm, cargo). `printenv`: the same in fish.
        let _ = tx.send(Command::new(shell).args(["-ilc", "/usr/bin/printenv PATH"]).stdin(Stdio::null()).stderr(Stdio::null()).output());
    });
    // A shell profile that waits for something must not keep the app from opening.
    let Ok(Ok(out)) = rx.recv_timeout(std::time::Duration::from_secs(3)) else { return };
    // The last line: a profile may print before it.
    if let Some(path) = String::from_utf8_lossy(&out.stdout).lines().last().filter(|l| l.starts_with('/')) {
        // SAFETY: called first in `run`; the thread above has sent its result and does nothing more.
        unsafe { std::env::set_var("PATH", path) };
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // First: changing the environment is only sound while there is no other thread.
    if cfg!(target_os = "macos") {
        adopt_login_path();
    }
    perf::START.get_or_init(std::time::Instant::now);
    let builder = tauri::Builder::default()
        // Must be registered first: a second launch forwards its arguments here, then exits.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            if let Some(path) = argv.get(1).map(|a| std::path::Path::new(&cwd).join(a)) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = projects::open_path(app, path, None, projects::Target::NewWindow).await {
                        tracing::warn!("open from second instance failed: {e}");
                    }
                });
            } else if let Some(w) = app.webview_windows().values().next() {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(chrome::TrafficLights::default())
        .manage(plugins::Plugins::default())
        .manage(projects::PendingFiles::default())
        .register_asynchronous_uri_scheme_protocol("absinthe-plugin", |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(plugins::serve_panel(&app, request.uri().path())));
        })
        .manage(watcher::Watchers::default())
        .manage(git::Picked::default())
        // Fires only for the macOS app menu (no menu elsewhere).
        .on_menu_event(|app, e| {
            if e.id() == quit::QUIT_ID {
                quit::request_quit(app);
            }
        });
    // Replaces Tauri's default macOS menu, whose Quit (`terminate:`) skips every unsaved-work check.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(quit::app_menu);
    let app = builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let settings = absinthe_core::persist::Store::new(data_dir.clone()).load_settings();
            logs::init(app.handle(), &settings.log_level);
            absinthe_i18n::set_language(&settings.language);
            // Before anything reads the data: the previous identifier's folders are copied once (never moved).
            let config_home = app.path().app_config_dir()?;
            let shipped = app.config().identifier == absinthe_core::migrate::IDENTIFIER;
            for dir in std::iter::once(&data_dir).chain((config_home != data_dir).then_some(&config_home)).filter(|_| shipped) {
                match absinthe_core::migrate::migrate_data_dir(&absinthe_core::migrate::old_dir_of(dir), dir) {
                    Ok(Some(r)) => tracing::warn!("données de {} copiées ({} fichiers, {} échecs)", r.from.display(), r.copied, r.failed.len()),
                    Ok(None) => {}
                    Err(e) => tracing::warn!("migration des données de {} impossible : {e}", dir.display()),
                }
            }
            let config_dir = lsp::config_dir(config_home);
            #[cfg(target_os = "macos")]
            app.set_menu(quit::app_menu(app.handle())?)?;
            app.manage(Core::new(app.handle().clone(), data_dir.clone(), &config_dir));
            agents::setup(app.handle(), data_dir.clone(), config_dir.clone());
            update::setup(app.handle());
            lsp::check_modules_after_update(app.handle());
            // The trusted folders, resolved in the background (`Trust::load` reads none: startup never waits on a share).
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move { project::resolve_trust(&handle, std::time::Duration::ZERO).await });
            // Its scripts are written into `<données>/shell/` now, those that changed.
            app.manage(Terminals::new(app.state::<Core>().sink.clone(), data_dir.join("shell")));
            app.manage(settings::watch_keybindings(app.handle(), config_dir.join(absinthe_core::settings::KEYBINDINGS)));
            // Built here rather than by tauri.conf.json (`create: false`): « Coller » in the menus reads the clipboard.
            let home = app.config().app.windows.iter().find(|w| w.label == "home").cloned().ok_or(tr!("rs.app.app.home_window_missing_from_the"))?;
            tauri::WebviewWindowBuilder::from_config(app.handle(), &home)?.enable_clipboard_access().build()?;
            let core = app.state::<Core>();
            core.app.lock().unwrap().register_window(WindowId("home".into()), None);
            // `absinthe <dossier ou fichier>` opens it at startup.
            if let Some(path) = std::env::args().nth(1) {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(w) = projects::open_path(handle.clone(), path.into(), Some(WindowId("home".into())), projects::Target::ThisWindow).await {
                        perf::scenario(handle, w).await;
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            windows::on_window_event(w, e);
            match e {
                tauri::WindowEvent::Resized(_)
                | tauri::WindowEvent::ScaleFactorChanged { .. }
                | tauri::WindowEvent::Focused(_)
                | tauri::WindowEvent::ThemeChanged(_) => chrome::reapply(w, &w.state::<chrome::TrafficLights>()),
                tauri::WindowEvent::Destroyed => {
                    chrome::forget(w.label(), &w.state::<chrome::TrafficLights>());
                    w.state::<git::Picked>().forget(w.label());
                    w.state::<state::Core>().git.forget_window(w.label());
                    w.state::<state::Core>().search.forget_window(w.label());
                    w.state::<state::Core>().palette.forget_window(&WindowId::from(w.label()));
                    agents::forget_window(w.app_handle(), w.label());
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            chrome::position_traffic_lights,
            windows::list_panels,
            windows::add_panel,
            windows::close_panel,
            windows::move_panel,
            windows::new_window,
            windows::open_home_window,
            windows::sibling_windows,
            windows::save_window_dock,
            windows::window_info,
            windows::begin_panel_drag,
            windows::drop_panel_here,
            windows::end_panel_drag_outside,
            projects::recent_projects,
            projects::home_overview,
            projects::home_detect,
            docker::docker_hosts,
            docker::docker_use_host,
            ssh::ssh_hosts,
            ssh::ssh_status,
            ssh::ssh_inspect,
            ssh::ssh_forward,
            ssh::ssh_answer,
            ssh::ssh_connect,
            ssh::ssh_disconnect,
            projects::git_clone,
            projects::git_clone_cancel,
            projects::forget_recent_project,
            projects::open_project,
            projects::take_pending_files,
            projects::close_workspace,
            projects::workspace_losses,
            projects::set_recent_folder,
            projects::close_project,
            projects::list_dir,
            projects::next_routes,
            projects::create_file,
            projects::create_dir,
            projects::rename_path,
            projects::delete_path,
            projects::reveal_path,
            documents::open_file,
            documents::open_diff,
            documents::open_document,
            documents::push_updates,
            documents::pull_updates,
            documents::save_document,
            documents::resolve_conflict,
            documents::panel_close_risk,
            lsp::lsp_send,
            lsp::lsp_diagnostics,
            lsp::lsp_lines,
            lsp::lsp_apply_edit,
            lsp::lsp_servers,
            lsp::lsp_workspace_symbols,
            palette::palette_files,
            lsp::lsp_log,
            lsp::lsp_restart,
            lsp::lsp_install,
            lsp::lsp_modules,
            lsp::lsp_update_module,
            lsp::lsp_install_module,
            lsp::lsp_reset_module,
            lsp::lsp_open_module_dir,
            cargo::cargo_run,
            cargo::cargo_stop,
            cargo::cargo_state,
            cargo::cargo_terminal,
            debug::debug_state,
            debug::debug_start,
            debug::debug_approve,
            debug::debug_request,
            debug::debug_stop,
            debug::debug_toggle_breakpoint,
            debug::debug_set_breakpoints,
            debug::debug_propose,
            debug::debug_add_configuration,
            terminals::open_terminal,
            terminals::attach_terminal,
            terminals::write_terminal,
            terminals::resize_terminal,
            terminals::ack_terminal,
            terminals::terminal_bytes,
            terminals::terminal_shells,
            term_complete::term_complete,
            term_complete::term_accept,
            term_complete::terminal_state,
            status::window_status,
            status::app_memory,
            status::perf_mode,
            perf::mark_interactive,
            git::git_status,
            git::git_output,
            git::git_op,
            git::git_cancel,
            git::git_loss,
            git::git_command_line,
            git::git_retry_in_terminal,
            git::git_branches,
            git::git_init,
            git::git_staged_diff,
            git::git_remotes,
            git::git_stashes,
            git::git_worktrees,
            git::git_file_at,
            git::file_text_at,
            git::pick_compare_file,
            git::git_changed_from,
            git::git_show,
            git::git_log,
            git::git_web_url,
            git::git_pr,
            git::git_pr_create,
            git::git_gh_terminal,
            git::git_discard_untracked,
            git::git_ignore,
            git::git_install_module,
            git::git_install_system,
            git::git_locate,
            project::project_profile,
            project::task_run,
            project::task_approve,
            project::task_stop,
            project::run_config_save,
            project::tool_install,
            project::project_trust_get,
            project::project_trust_grant,
            project::project_trust_revoke,
            docker::docker_open,
            docker::docker_act,
            docker::docker_logs,
            docker::docker_stats,
            docker::docker_inspect,
            docker::docker_start_engine,
            docker::docker_install_command,
            docker::docker_terminal,
            docker::compose_info,
            db::db_list,
            db::db_save,
            db::db_delete,
            db::db_parse_url,
            db::db_test,
            db::db_children,
            db::db_table,
            db::db_close,
            db::db_detect,
            db::db_classify,
            db::db_console_open,
            db::db_console_load,
            db::db_console_save,
            db::db_run,
            db::db_run_control,
            db::db_provision_plan,
            db::db_provision,
            db::db_connection_url,
            db::env_preview,
            db::env_apply,
            db::redis_scan,
            db::redis_value,
            db::redis_command,
            environments::env_list,
            environments::env_save,
            environments::env_switch,
            db::db_history,
            db::db_export,
            db::db_schema,
            db::db_statement_at,
            deps::deps_list,
            deps::deps_check,
            deps::deps_cancel,
            deps::deps_command,
            deps::deps_run,
            search::search_start,
            search::search_cancel,
            search::search_preview,
            search::search_replace,
            settings::get_settings,
            settings::set_settings,
            settings::get_keybindings,
            settings::set_keybindings,
            settings::open_keybindings,
            settings::legacy_data,
            settings::legacy_data_delete,
            quit::quit_app,
            update::update_state,
            update::update_check,
            update::update_at_next_start,
            lsp::take_module_notices,
            update::update_download,
            update::update_install,
            logs::log_frontend,
            logs::logs_read,
            logs::logs_open_folder,
            logs::last_crash,
            logs::dismiss_crash,
            diagnostics::diagnostics_prepare,
            diagnostics::diagnostics_save,
            settings::settings_export,
            settings::settings_import_preview,
            settings::settings_import,
            plugins::plugins_list,
            plugins::plugins_merged,
            plugins::plugin_plan,
            plugins::plugin_change,
            plugins::plugin_run_command,
            plugins::plugin_run_terminal,
            plugins::plugin_panel_message,
            plugins::plugin_event,
            plugins::plugin_log,
            plugins::plugin_pick_answer,
            plugins::plugins_browse,
            plugins::plugin_indexes,
            plugins::plugin_indexes_set,
            agents::agents_detect,
            agents::sessions_list,
            agents::agents_specs,
            agents::agent_actions, agents::agent_latest,
            agents::agent_terminal,
            agents::mcp_list,
            agents::mcp_set,
            agents::mcp_import,
            agents::session_rename,
            agents::session_new,
            agents::session_prompt,
            agents::session_resume,
            agents::session_cancel,
            agents::session_set_mode,
            agents::session_stop,
            agents::session_answer,
            agents::session_close,
            agents::session_forget,
            agents::session_history,
            agents::session_context,
            agents::project_agent_trust,
            agents::project_agent_trust_approve,
            agents::agent_rules_get,
            agents::agent_rules_set,
            agents::agents_dashboard,
            agents::proposals_list,
            agents::proposals_file,
            agents::proposals_apply,
            agents::proposals_reject,
            agents::proposals_undo,
            agents::proposals_accepted,
            secrets::secret_set,
            secrets::secret_delete,
            secrets::secret_exists,
            agents::agents_output,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| match event {
        // Closing the last window: Windows quits, macOS keeps running (Dock icon reopens a window).
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            api.prevent_exit();
            // Windows: the last window closed. Cargo runs, debugging sessions and language servers are stopped first (they would outlive the app).
            if quits_when_no_window(Platform::current()) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    // Git writes under way (a stalled push) are killed with their job; cancelled first, cleanly.
                    app.state::<Core>().git.cancel_all();
                    cargo::stop_all(&app).await;
                    app.state::<Core>().dap.stop_all().await;
                    app.state::<Core>().lsp.shutdown_all().await;
                    agents::shutdown(&app).await;
                    // The last project's breakpoints, written in the background when it closed: on disk before exiting.
                    let breakpoints = app.state::<Core>().breakpoints.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || breakpoints.save_closed()).await;
                    app.exit(0);
                });
            }
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { has_visible_windows: false, .. } => {
            let _ = windows::create_window(app, windows::NewWindow { workspace: None, bounds: None, maximized: false, at: None });
        }
        // « Ouvrir avec › Absinthe »: macOS sends the files as events, not as arguments.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            for path in urls.iter().filter_map(|u| u.to_file_path().ok()) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = projects::open_path(app, path, None, projects::Target::NewWindow).await {
                        tracing::warn!("ouverture demandée par le système : {e}");
                    }
                });
            }
        }
        _ => {
            let _ = app;
        }
    });
}
