//! The command registry, in the order of the palette: titles, categories, icons,
//! shortcuts and when each applies. What a command does is an `Act` the workbench runs.
use std::path::PathBuf;

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;

use crate::keymap;

/// A Lucide icon of the bundled set, or one of the app's own (`brand/…`) where the set lacks it.
#[derive(Clone, Copy)]
pub enum Glyph {
    Lucide(IconName),
    Svg(&'static str),
}

/// What the window knows when the commands are listed (`Ctx` and the registry's `Deps`).
#[derive(Default, Clone)]
pub struct Ctx {
    pub file: Option<PathBuf>,
    /// The active panel is a code editor.
    pub editor: bool,
    pub has_tab: bool,
    pub several_tabs: bool,
    pub restricted: bool,
    pub cargo: bool,
    pub repo: bool,
    pub staged: bool,
    pub chosen_task: bool,
    pub errors: bool,
    /// Language servers run for the project (`hasServers`).
    // shortcut: the project's servers, not the active file's, until the palette asks the core which serve this file.
    pub servers: bool,
    /// A debugging session runs; it is stopped.
    pub session: bool,
    pub stopped: bool,
    /// The agent session the conversation shows: (it can stop, it can resume).
    pub agent_session: Option<(bool, bool)>,
    /// The agents of the table: id, name (« Nouvelle session <agent> »).
    pub agents: Vec<(String, String)>,
    /// What the active plugins declare: their commands and panels follow the built-in ones.
    pub plugins: std::sync::Arc<absinthe_plugins::contributions::Merged>,
}

/// What a command does, run by the workbench (`Workbench::run_act`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Palette(&'static str, &'static str),
    Save,
    /// The active editor's search bar.
    Find,
    ToggleComment,
    Reveal,
    RevealOs,
    CopyPath,
    CloseTab,
    SplitRight,
    SplitBelow,
    CloseOthers,
    CloseAll,
    OpenProject,
    CloseProject,
    ResetLayout,
    Home,
    NewWindow,
    NewTerminal,
    Explorer,
    Search,
    Problems,
    /// « Réglages », on a tab.
    Settings(crate::settings::Tab),
    /// « Git »: the panel (`"panel"`, `"commit"`, `"branch"`) or a write (`"fetch"`, `"pull"`, `"push"`, `"stash"`).
    Git(&'static str),
    /// « Sortie », on an entry (`selectOutput`) when given.
    Output(Option<&'static str>),
    Deps,
    Docker,
    /// The debugger (`debug.*`, `view.debug*`, `editor.toggleBreakpoint`): `start`, `run`, `stop`, `pause`, `next`,
    /// `stepIn`, `stepOut`, `view`, `console`, `breakpoint`.
    Debug(&'static str),
    /// A language command of the active editor (`lsp.*`): `quickFix`, `rename`, `definition`, `references`, `format`.
    Lsp(&'static str),
    History,
    RunTask,
    Trust,
    Untrust,
    NextTab,
    PrevTab,
    /// « Créer un paquet de diagnostic ».
    Diagnostics,
    /// « Ouvrir le dossier des journaux ».
    Logs,
    /// The agents (`agents.*`): `toggle`, `ask`, `fix`, `layout`, `layoutCode`, `rename`, `stop`, `resume`, `continue`,
    /// `close`.
    Agents(&'static str),
    /// `db.*`: « toggle », « console ».
    Db(&'static str),
    /// Cargo (`cargo.*`, `view.cargo`, `Ctrl+F9`): `panel`, `build`, `check`, `clippy`, `stop`.
    Cargo(&'static str),
    /// « Routes Next.js ».
    Routes,
    /// « Customize the tool bar ».
    Toolbar,
    /// « Nouvelle session <agent> »: the agent's place in the table.
    NewSession(usize),
    /// A plugin's command (its id, `<plugin>.<name>`).
    Plugin(&'static str),
    /// « Ouvrir le panneau … » of a plugin: plugin, panel.
    PluginPanel(&'static str, &'static str),
    /// « Détacher dans une nouvelle fenêtre ».
    Detach,
    /// « Aperçu Markdown / Slint ».
    Preview,
    /// « Aide » (F1).
    Help,
    /// « Ouvrir keybindings.json ».
    KeybindingsFile,
    /// « Dépendances : vérifier les mises à jour ».
    DepsCheck,
}

pub struct Command {
    #[expect(dead_code, reason = "names the command where the list is built")]
    pub id: &'static str,
    pub title: String,
    pub category: String,
    pub icon: Glyph,
    /// The binding (`keymap.rs`) whose keys it shows.
    pub shortcut: Option<&'static str>,
    pub act: Act,
}

fn is_preview(file: &Option<PathBuf>) -> bool {
    file.as_ref().and_then(|f| f.extension()).is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown") || e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("slint"))
}

fn is_slint(file: &Option<PathBuf>) -> bool {
    file.as_ref().and_then(|f| f.extension()).is_some_and(|e| e.eq_ignore_ascii_case("slint"))
}

/// A command id made at run time (`agents.new.<agent>`), kept once for the app's life.
fn intern(id: String) -> &'static str {
    static IDS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut ids = IDS.lock().unwrap();
    if let Some(found) = ids.iter().find(|i| **i == id) {
        return found;
    }
    let leaked: &'static str = Box::leak(id.into_boxed_str());
    ids.push(leaked);
    leaked
}

/// The commands that apply in `ctx`, in the registry's order.
pub fn registered(ctx: &Ctx) -> Vec<Command> {
    use Glyph::{Lucide as L, Svg};
    use IconName as I;
    let mut out = Vec::new();
    let mut add = |when: bool, id: &'static str, title: Option<String>, category: String, icon: Glyph, shortcut: Option<&'static str>, act: Act| {
        if when {
            out.push(Command { id, title: title.unwrap_or_else(|| shortcut.map(keymap::title).unwrap_or_default()), category, icon, shortcut, act });
        }
    };
    let (file, editor, tab) = (ctx.file.is_some(), ctx.editor, ctx.has_tab);
    // Fichier et éditeur
    add(file, "shortcut.save", None, tr!("builtin.file").to_string(), L(I::Save), Some("save"), Act::Save);
    add(file, "shortcut.find", None, tr!("builtin.file").to_string(), L(I::Search), Some("find"), Act::Find);
    add(file, "file.goToLine", None, tr!("builtin.file").to_string(), L(I::ArrowDownToLine), Some("goToLine"), Act::Palette("all", ":"));
    add(true, "file.quickOpen", None, tr!("builtin.file").to_string(), L(I::FileSearch), Some("quickOpen"), Act::Palette("files", ""));
    add(true, "palette.commands", None, "Palette".into(), L(I::Command), Some("commands"), Act::Palette("commands", ""));
    add(is_preview(&ctx.file), "shortcut.preview", None, tr!("builtin.file").to_string(), L(I::Eye), Some("preview"), Act::Preview);
    add(file, "file.reveal", Some(tr!("builtin.reveal_in_the_ide_explorer").to_string()), tr!("builtin.file").to_string(), L(I::ListTree), None, Act::Reveal);
    add(file, "file.revealOs", Some(tr!("builtin.reveal_in_the_system_file").to_string()), tr!("builtin.file").to_string(), L(I::FolderOpen), None, Act::RevealOs);
    add(file, "file.copyPath", Some(tr!("builtin.copy_file_path").to_string()), tr!("builtin.file").to_string(), L(I::Copy), None, Act::CopyPath);
    add(editor, "editor.toggleComment", None, tr!("builtin.editor").to_string(), L(I::MessageSquareCode), Some("toggleComment"), Act::ToggleComment);
    add(editor, "editor.toggleBreakpoint", None, tr!("builtin.debug").to_string(), L(I::CircleDot), Some("toggleBreakpoint"), Act::Debug("breakpoint"));
    // Onglets, projet, fenêtres
    add(true, "shortcut.closeTab", None, tr!("builtin.tabs").to_string(), L(I::X), Some("closeTab"), Act::CloseTab);
    add(true, "shortcut.nextTab", None, tr!("builtin.tabs").to_string(), L(I::ArrowRight), Some("nextTab"), Act::NextTab);
    add(true, "shortcut.prevTab", None, tr!("builtin.tabs").to_string(), L(I::ArrowLeft), Some("prevTab"), Act::PrevTab);
    add(tab, "tab.splitRight", Some(tr!("builtin.split_right").to_string()), tr!("builtin.tabs").to_string(), L(I::Columns2), None, Act::SplitRight);
    add(tab, "tab.splitBelow", Some(tr!("builtin.split_down").to_string()), tr!("builtin.tabs").to_string(), L(I::Rows2), None, Act::SplitBelow);
    add(tab, "tab.detach", Some(tr!("builtin.detach_to_a_new_window").to_string()), tr!("builtin.tabs").to_string(), L(I::SquareArrowOutUpRight), None, Act::Detach);
    add(ctx.several_tabs, "tab.closeOthers", Some(tr!("builtin.close_other_tabs").to_string()), tr!("builtin.tabs").to_string(), L(I::CopyX), None, Act::CloseOthers);
    add(tab, "tab.closeAll", Some(tr!("builtin.close_all_tabs").to_string()), tr!("builtin.tabs").to_string(), L(I::SquareX), None, Act::CloseAll);
    add(true, "shortcut.openProject", None, tr!("builtin.project").to_string(), L(I::FolderOpen), Some("openProject"), Act::OpenProject);
    add(true, "project.close", Some(tr!("builtin.close_project").to_string()), tr!("builtin.project").to_string(), L(I::FolderX), None, Act::CloseProject);
    add(ctx.restricted, "project.trust", Some(tr!("builtin.trust_project").to_string()), tr!("builtin.project").to_string(), L(I::ShieldCheck), None, Act::Trust);
    add(!ctx.restricted, "project.untrust", Some(tr!("builtin.remove_trust").to_string()), tr!("builtin.project").to_string(), L(I::ShieldOff), None, Act::Untrust);
    add(true, "project.resetLayout", Some(tr!("builtin.reset_layout").to_string()), tr!("builtin.project").to_string(), L(I::LayoutDashboard), None, Act::ResetLayout);
    add(true, "window.home", Some(tr!("builtin.open_home").to_string()), tr!("builtin.window").to_string(), L(I::House), None, Act::Home);
    add(true, "shortcut.newWindow", None, tr!("builtin.window").to_string(), L(I::AppWindow), Some("newWindow"), Act::NewWindow);
    // Terminal, réglages, affichage
    add(true, "shortcut.newTerminal", None, "Terminal".into(), L(I::SquareTerminal), Some("newTerminal"), Act::NewTerminal);
    add(true, "shortcut.settings", None, tr!("builtin.settings").to_string(), L(I::Settings2), Some("settings"), Act::Settings(crate::settings::Tab::General));
    add(true, "settings.keys", Some(tr!("builtin.settings_shortcuts").to_string()), tr!("builtin.settings").to_string(), L(I::Keyboard), None, Act::Settings(crate::settings::Tab::Keys));
    add(true, "settings.keybindingsFile", Some(tr!("builtin.open_keybindings_json").to_string()), tr!("builtin.settings").to_string(), L(I::FileBraces), None, Act::KeybindingsFile);
    add(true, "settings.updates", Some(tr!("builtin.check_for_updates").to_string()), tr!("builtin.settings").to_string(), L(I::CircleArrowUp), None, Act::Settings(crate::settings::Tab::Updates));
    add(true, "settings.security", Some(tr!("builtin.settings_security").to_string()), tr!("builtin.settings").to_string(), L(I::ShieldCheck), None, Act::Settings(crate::settings::Tab::Security));
    add(true, "shortcut.pluginsPanel", None, tr!("builtin.settings").to_string(), L(I::Package), Some("pluginsPanel"), Act::Settings(crate::settings::Tab::Plugins));
    add(true, "shortcut.help", None, tr!("builtin.settings").to_string(), L(I::CircleQuestionMark), Some("help"), Act::Help);
    add(true, "help.diagnostics", Some(tr!("builtin.create_a_diagnostic_bundle").to_string()), tr!("builtin.settings").to_string(), L(I::FileSearch), None, Act::Diagnostics);
    add(true, "help.logs", Some(tr!("builtin.open_the_logs_folder").to_string()), tr!("builtin.settings").to_string(), L(I::FolderOpen), None, Act::Logs);
    add(true, "view.files", Some(tr!("builtin.explorer").to_string()), tr!("builtin.view").to_string(), L(I::Files), None, Act::Explorer);
    add(true, "shortcut.searchPanel", None, tr!("builtin.search").to_string(), L(I::Search), Some("searchPanel"), Act::Search);
    add(true, "shortcut.depsPanel", None, tr!("builtin.view").to_string(), L(I::Package), Some("depsPanel"), Act::Deps);
    add(true, "shortcut.dockerPanel", None, tr!("builtin.view").to_string(), L(I::Container), Some("dockerPanel"), Act::Docker);
    add(true, "shortcut.dbPanel", None, tr!("builtin.view").to_string(), L(I::Database), Some("dbPanel"), Act::Db("toggle"));
    add(true, "db.console", Some(tr!("builtin.databases_new_sql_console").to_string()), tr!("builtin.databases").to_string(), L(I::Database), None, Act::Db("console"));
    add(!ctx.restricted, "deps.check", Some(tr!("builtin.dependencies_check_for_updates").to_string()), tr!("builtin.dependencies").to_string(), L(I::CloudDownload), None, Act::DepsCheck);
    add(true, "shortcut.problems", None, tr!("builtin.view").to_string(), L(I::CircleAlert), Some("problems"), Act::Problems);
    add(true, "view.output", Some(tr!("builtin.language_server_output").to_string()), tr!("builtin.view").to_string(), L(I::ScrollText), None, Act::Output(None));
    add(true, "view.routes", Some(tr!("builtin.next_js_routes").to_string()), tr!("builtin.view").to_string(), L(I::Route), None, Act::Routes);
    add(true, "view.toolbar", Some(tr!("rs.app.toolbar.customize").to_string()), tr!("builtin.view").to_string(), L(I::LayoutPanelLeft), None, Act::Toolbar);
    add(true, "view.debug", Some(tr!("builtin.run_and_debug").to_string()), tr!("builtin.view").to_string(), L(I::Bug), None, Act::Debug("view"));
    add(true, "view.debugConsole", Some(tr!("builtin.debug_console").to_string()), tr!("builtin.view").to_string(), L(I::PanelBottom), None, Act::Debug("console"));
    add(ctx.cargo, "view.cargo", Some(tr!("builtin.cargo_panel").to_string()), tr!("builtin.view").to_string(), L(I::Hammer), None, Act::Cargo("panel"));
    // Langage: quickFix and completion in any editor, the others need a server.
    for (id, icon, shortcut, act) in [
        ("lsp.quickFix", I::Wand, "quickFix", Act::Lsp("quickFix")),
        ("lsp.completion", I::TextCursorInput, "completion", Act::Lsp("completion")),
        ("lsp.signature", I::Parentheses, "signature", Act::Lsp("signature")),
        ("lsp.rename", I::Pencil, "rename", Act::Lsp("rename")),
        ("lsp.definition", I::Crosshair, "definition", Act::Lsp("definition")),
        ("lsp.references", I::Link, "references", Act::Lsp("references")),
        ("lsp.format", I::TextAlignStart, "format", Act::Lsp("format")),
    ] {
        let any = matches!(shortcut, "quickFix" | "completion");
        add(editor && (any || ctx.servers), id, None, tr!("builtin.language").to_string(), L(icon), Some(shortcut), act);
    }
    // Cargo
    add(ctx.cargo, "shortcut.cargoBuild", None, "Cargo".into(), L(I::Hammer), Some("cargoBuild"), Act::Cargo("build"));
    add(ctx.cargo || is_slint(&ctx.file), "cargo.check", Some(tr!("builtin.validate_cargo_check").to_string()), "Cargo".into(), L(I::Wrench), None, Act::Cargo("check"));
    add(ctx.cargo, "cargo.clippy", Some(tr!("builtin.check_with_clippy").to_string()), "Cargo".into(), L(I::ShieldCheck), None, Act::Cargo("clippy"));
    add(ctx.cargo, "cargo.stop", Some(tr!("builtin.stop_cargo").to_string()), "Cargo".into(), L(I::OctagonX), None, Act::Cargo("stop"));
    // Débogage
    add(true, "debug.start", None, tr!("builtin.debug").to_string(), L(I::Bug), Some("debugStart"), Act::Debug("start"));
    add(!ctx.session, "debug.run", None, tr!("builtin.debug").to_string(), L(I::Play), Some("debugRun"), Act::Debug("run"));
    add(ctx.session, "debug.stop", None, tr!("builtin.debug").to_string(), L(I::Square), Some("debugStop"), Act::Debug("stop"));
    add(ctx.session && !ctx.stopped, "debug.pause", None, tr!("builtin.debug").to_string(), L(I::Pause), Some("debugPause"), Act::Debug("pause"));
    add(ctx.stopped, "debug.stepOver", None, tr!("builtin.debug").to_string(), L(I::Redo2), Some("stepOver"), Act::Debug("next"));
    add(ctx.stopped, "debug.stepInto", None, tr!("builtin.debug").to_string(), L(I::ArrowDownToDot), Some("stepInto"), Act::Debug("stepIn"));
    add(ctx.stopped, "debug.stepOut", None, tr!("builtin.debug").to_string(), L(I::ArrowUpFromDot), Some("stepOut"), Act::Debug("stepOut"));
    // Git
    add(true, "shortcut.gitPanel", None, "Git".into(), L(I::GitBranch), Some("gitPanel"), Act::Git("panel"));
    add(true, "git.history", None, "Git".into(), Svg("brand/history.svg"), Some("gitHistory"), Act::History);
    add(ctx.repo && ctx.staged, "git.commit", Some(tr!("builtin.git_commit_staged_files").to_string()), "Git".into(), L(I::GitCommitHorizontal), None, Act::Git("commit"));
    for (id, title, icon) in [("git.fetch", "Git : fetch", I::Download), ("git.pull", "Git : pull", I::ArrowDown), ("git.push", "Git : push", I::ArrowUp), ("git.stash", "Git : stash", I::Archive)] {
        add(ctx.repo, id, Some(title.into()), "Git".into(), L(icon), None, Act::Git(&id[4..]));
    }
    add(ctx.repo, "git.branch", Some(tr!("builtin.git_new_branch").to_string()), "Git".into(), L(I::GitBranchPlus), None, Act::Git("branch"));
    add(ctx.repo, "git.output", Some(tr!("builtin.open_git_output").to_string()), "Git".into(), L(I::Braces), None, Act::Output(Some("Git")));
    // Tâches
    add(ctx.chosen_task, "task.run", None, tr!("builtin.tasks").to_string(), L(I::Play), Some("runTask"), Act::RunTask);
    // Agents
    add(true, "shortcut.agentsDashboard", None, "Agents".into(), L(I::Sparkles), Some("agentsDashboard"), Act::Agents("toggle"));
    add(true, "shortcut.askAgent", None, "Agents".into(), L(I::MessageSquarePlus), Some("askAgent"), Act::Agents("ask"));
    add(!ctx.restricted && ctx.errors, "agents.fixErrors", Some(tr!("builtin.agents_fix_project_errors").to_string()), "Agents".into(), L(I::Sparkles), None, Act::Agents("fix"));
    add(true, "agents.layout", Some(tr!("builtin.agents_agents_layout_sessions_conversation").to_string()), "Agents".into(), L(I::LayoutDashboard), None, Act::Agents("layout"));
    add(true, "agents.layoutCode", Some(tr!("builtin.agents_code_layout").to_string()), "Agents".into(), L(I::LayoutDashboard), None, Act::Agents("layoutCode"));
    let shown = ctx.agent_session;
    add(shown.is_some(), "agents.rename", Some(tr!("builtin.agents_rename_session").to_string()), "Agents".into(), L(I::Pencil), None, Act::Agents("rename"));
    add(shown.is_some_and(|s| s.0), "agents.stop", Some(tr!("builtin.agents_stop_session").to_string()), "Agents".into(), L(I::Square), None, Act::Agents("stop"));
    add(shown.is_some_and(|s| s.1), "agents.resume", Some(tr!("builtin.agents_resume_session").to_string()), "Agents".into(), L(I::Play), None, Act::Agents("resume"));
    add(shown.is_some(), "agents.continue", Some(tr!("builtin.agents_new_session_with_this").to_string()), "Agents".into(), L(I::GitFork), None, Act::Agents("continue"));
    add(shown.is_some(), "agents.close", Some(tr!("builtin.agents_close_session").to_string()), "Agents".into(), L(I::X), None, Act::Agents("close"));
    // A session runs the project's code: trusted projects only.
    for (i, (id, name)) in ctx.agents.iter().enumerate() {
        add(!ctx.restricted, intern(format!("agents.new.{id}")), Some(tr!("builtin.new_session", name = name.as_str())), "Agents".into(), L(I::Sparkles), None, Act::NewSession(i));
    }
    // The plugins': registered after the built-in ones, under their plugin's id.
    for c in &ctx.plugins.commands {
        add(true, intern(format!("plugin.{}", c.item.id)), Some(c.item.title.clone()), c.plugin.clone(), L(I::Package), None, Act::Plugin(intern(c.item.id.clone())));
    }
    for p in &ctx.plugins.panels {
        let title = tr!("pluginHost.open_panel", title = p.item.title.as_str());
        add(true, intern(format!("plugin-panel.{}.{}", p.plugin, p.item.id)), Some(title), p.plugin.clone(), L(I::Package), None, Act::PluginPanel(intern(p.plugin.clone()), intern(p.item.id.clone())));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_file_the_list_starts_with_the_general_commands() {
        absinthe_i18n::set_language("fr");
        let list = registered(&Ctx::default());
        let titles: Vec<_> = list.iter().take(3).map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Aller au fichier", "Afficher toutes les commandes", "Fermer l’onglet"]);
    }
}
