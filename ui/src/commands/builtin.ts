import { useEffect } from "react";
import { useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import { toggleComment } from "@codemirror/commands";
import {
  AlignLeft, AppWindow, Archive, ArrowDown, ArrowDownToDot, ArrowDownToLine, ArrowLeft, ArrowRight, ArrowUp, ArrowUpFromDot, Braces, Bug,
  CircleAlert, CircleArrowUp, CircleDot, CloudDownload, Container, Columns2, Database, Command as CommandIcon, Copy, CopyX, Crosshair, Download, Eye, FileJson, FileSearch, Files, FolderOpen, FolderX,
  GitBranch, GitBranchPlus, GitFork, GitCommitHorizontal, Hammer, History, House, Keyboard, LayoutDashboard, Link, ListTree, MessageSquareCode, OctagonX,
  MessageSquarePlus, Package, PanelBottom, Pause, Pencil, Play, Redo2, Route, Rows2, Save, ScrollText, Search, Settings2, ShieldCheck, ShieldOff, Sparkles, Square, SquareArrowOutUpRight,
  SquareTerminal, Wand, Wrench, X, XSquare, CircleQuestionMark, TextCursorInput, Parentheses } from "lucide-react";
import { core } from "../lib/core";
import { copyText, useFail, type Fail } from "../lib/clipboard";
import { settings } from "../lib/settings";
import { editorCommands } from "../editor/commands";
import { buildWithCargo } from "../lsp/CargoPanel";
import { selectOutput } from "../lsp/ServerStatus";
import { resetLayout } from "../dock/sync";
import { closePanels, detachPanel, splitPanel } from "../dock/GroupActions";
import { isSlint } from "../editor/languages";
import { isMarkdown } from "../markdown/openPreview";
import { useDebugActions } from "../debug/DebugToolbar";
import { current, debugView } from "../debug/session";
import { useRunOp } from "../git/confirmLoss";
import { countProblems } from "../lsp/problems";
import { diagnosticsStore } from "../lsp/clients";
import { GIT_OUTPUT, groups, setHistoryPath, useGit } from "../git/gitStore";
import { blockedLabel, projectView, restricted } from "../project/projectStore";
import { resolveChoice, runItems } from "../project/runConfigs";
import { useRunActions } from "../project/RunWidget";
import { useWorkbench, type WorkbenchValue } from "../workbench/context";
import { closeProjectAsking } from "../workbench/openProject";
import { BINDINGS, type ShortcutId } from "../workbench/keymap";
import { getCommand, registerCommand, type Command, type Ctx } from "./registry";
import { setQuickWindow } from "./quickActions";
import { runDepAction } from "../deps/DependenciesPanel";
import { deps as depsCore } from "../deps/depsStore";
import { askSettingsTab } from "../settings/SettingsPanel";
import { updateCore } from "../update/updateStore";
import { terminalSuggestions } from "../terminal/TerminalPanel";
import { invoke } from "@tauri-apps/api/core";
import { useAgentSpecs } from "../agents/agentsStore";
import { startSession } from "../agents/actions";
import { applyPreset } from "../agents/layoutPreset";
import { fixWithAgent } from "../agents/fixActions";
import { groupProblems } from "../lsp/problems";
import { db as dbApi } from "../db/dbStore";
import { shownSession } from "../agents/agentsStore";
import { canResume, canStop, closeSession, continueInNewSession, renameSession, resumeSession, stopSession } from "../agents/sessionActions";
import { tr, trn } from "../lib/i18n.ts";

// The actions the IDE already had (fichiers, éditeur, onglets, fenêtres, terminal, réglages, affichage, langage, Cargo,
// débogage, Git, recherche, tâches), declared once in the registry: the palette lists them, menus read their title and
// keys from it. Declared when this module loads; they run once `BuiltinCommands` (inside the workbench) gave them the
// window's actions.
//
// Left out, on purpose: actions on a given item that only its own list knows (a file of the tree, a change of « Git »,
// a stash, a branch of the picker, a frame of the call stack…), and the panels' own toggles (« Amend », search options).

interface Deps {
  wb: WorkbenchValue;
  debug: ReturnType<typeof useDebugActions>;
  tasks: ReturnType<typeof useRunActions>;
  git: ReturnType<typeof useRunOp>;
  gitView: ReturnType<typeof useGit>;
  dialogs: DialogsValue;
  fail: Fail;
}
let deps: Deps | null = null;

const labelOf = (id: ShortcutId) => BINDINGS.find((b) => b.id === id)!.label;
const activePanel = (d: Deps) => d.wb.dock?.activePanel;
const activeEditor = (d: Deps) => editorCommands(activePanel(d)?.id);
const hasServers = (d: Deps) => Boolean(activeEditor(d)?.servers.length);

type Def = Omit<Command, "when" | "run" | "title"> & { title?: string; when?: (ctx: Ctx, d: Deps) => boolean; run: (d: Deps, ctx: Ctx) => unknown };

function define(c: Def) {
  const title = c.title ?? labelOf(c.shortcut!);
  registerCommand({
    ...c,
    title,
    when: (ctx) => deps !== null && (c.when?.(ctx, deps) ?? true),
    run: (ctx) => void (deps && c.run(deps, ctx)),
  });
}

/** A window shortcut's action as a command: its title and keys are the binding's. */
const shortcut = (id: ShortcutId, category: string, icon: Command["icon"], when?: Def["when"]) =>
  define({ id: `shortcut.${id}`, category, shortcut: id, icon, when, run: (d) => d.wb.runShortcut(id) });

const inFile = (ctx: Ctx) => Boolean(ctx.file);
const cargoProject = (ctx: Ctx) => Boolean(ctx.profile?.packageManagers.some((m) => m.kind === "cargo"));
const inEditor = (ctx: Ctx, d: Deps) => Boolean(ctx.file && activeEditor(d)?.view);

// Fichier et éditeur
shortcut("save", tr("builtin.file"), Save, inFile);
shortcut("find", tr("builtin.file"), Search, inFile);
define({ id: "file.goToLine", category: tr("builtin.file"), shortcut: "goToLine", icon: ArrowDownToLine, when: inFile, run: (d) => d.wb.openPalette("all", ":") });
define({ id: "file.quickOpen", category: tr("builtin.file"), shortcut: "quickOpen", icon: FileSearch, run: (d) => d.wb.openPalette("files") });
define({ id: "palette.commands", category: "Palette", shortcut: "commands", icon: CommandIcon, run: (d) => d.wb.openPalette("commands") });
shortcut("preview", tr("builtin.file"), Eye, (ctx) => Boolean(ctx.file && (isMarkdown(ctx.file) || isSlint(ctx.file))));
define({ id: "file.reveal", title: tr("builtin.reveal_in_the_ide_explorer"), category: tr("builtin.file"), icon: ListTree, when: inFile, run: (d, ctx) => d.wb.revealFile(ctx.file!) });
define({ id: "file.revealOs", title: tr("builtin.reveal_in_the_system_file"), category: tr("builtin.file"), icon: FolderOpen, when: inFile, run: (d, ctx) => core.revealPath(d.wb.workspace.id, ctx.file!).catch(d.fail) });
define({ id: "file.copyPath", title: tr("builtin.copy_file_path"), category: tr("builtin.file"), icon: Copy, when: inFile, run: (d, ctx) => copyText(ctx.file!, d.fail) });
define({
  id: "editor.toggleComment", category: tr("builtin.editor"), shortcut: "toggleComment", icon: MessageSquareCode, when: inEditor,
  run: (d) => { const v = activeEditor(d)!.view!; v.focus(); toggleComment(v); },
});
define({
  id: "editor.toggleBreakpoint", category: tr("builtin.debug"), shortcut: "toggleBreakpoint", icon: CircleDot, when: inEditor,
  run: (d, ctx) => {
    const v = activeEditor(d)!.view!;
    return core.debugToggleBreakpoint(d.wb.windowLabel, ctx.file!, v.state.doc.lineAt(v.state.selection.main.head).number).catch(d.fail);
  },
});
// Onglets, projet, fenêtres
shortcut("closeTab", tr("builtin.tabs"), X);
shortcut("nextTab", tr("builtin.tabs"), ArrowRight);
shortcut("prevTab", tr("builtin.tabs"), ArrowLeft);
const hasTab = (_: Ctx, d: Deps) => Boolean(activePanel(d));
define({ id: "tab.splitRight", title: tr("builtin.split_right"), category: tr("builtin.tabs"), icon: Columns2, when: hasTab, run: (d) => splitPanel(d.wb.dock!, d.wb.windowLabel, activePanel(d)!, "right").catch(d.fail) });
define({ id: "tab.splitBelow", title: tr("builtin.split_down"), category: tr("builtin.tabs"), icon: Rows2, when: hasTab, run: (d) => splitPanel(d.wb.dock!, d.wb.windowLabel, activePanel(d)!, "below").catch(d.fail) });
define({ id: "tab.detach", title: tr("builtin.detach_to_a_new_window"), category: tr("builtin.tabs"), icon: SquareArrowOutUpRight, when: hasTab, run: (d) => detachPanel(d.wb.windowLabel, activePanel(d)!.id).catch(d.fail) });
define({
  id: "tab.closeOthers", title: tr("builtin.close_other_tabs"), category: tr("builtin.tabs"), icon: CopyX, when: (_, d) => (activePanel(d)?.group.panels.length ?? 0) > 1,
  run: (d) => { const p = activePanel(d)!; closePanels(d.wb.dock!, d.wb.windowLabel, p.group.panels.filter((o) => o.id !== p.id).map((o) => o.id), d.dialogs); },
});
define({ id: "tab.closeAll", title: tr("builtin.close_all_tabs"), category: tr("builtin.tabs"), icon: XSquare, when: hasTab, run: (d) => closePanels(d.wb.dock!, d.wb.windowLabel, activePanel(d)!.group.panels.map((o) => o.id), d.dialogs) });
shortcut("openProject", tr("builtin.project"), FolderOpen);
define({ id: "project.close", title: tr("builtin.close_project"), category: tr("builtin.project"), icon: FolderX, run: (d) => closeProjectAsking(d.wb.windowLabel, d.dialogs) });
// Confiance (conception phase 3 §12): the banner's and the status bar badge's choice, and the way back.
define({ id: "project.trust", title: tr("builtin.trust_project"), category: tr("builtin.project"), icon: ShieldCheck, when: () => restricted(), run: (d) => core.projectTrustGrant(d.wb.workspace.root).catch(d.fail) });
define({ id: "project.untrust", title: tr("builtin.remove_trust"), category: tr("builtin.project"), icon: ShieldOff, when: () => projectView().trust?.trusted === true, run: (d) => untrust(d) });
define({ id: "project.resetLayout", title: tr("builtin.reset_layout"), category: tr("builtin.project"), icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && resetLayout(d.wb.dock, d.wb.windowLabel) });
define({ id: "window.home", title: tr("builtin.open_home"), category: tr("builtin.window"), icon: House, run: () => core.openHomeWindow() });
shortcut("newWindow", tr("builtin.window"), AppWindow);
// Terminal, réglages, affichage
shortcut("newTerminal", "Terminal", SquareTerminal);
define({
  id: "terminal.suggest", category: "Terminal", shortcut: "terminalSuggest", icon: SquareTerminal,
  when: (_, d) => settings().terminalSuggestions && terminalSuggestions.has(activePanel(d)?.id ?? ""), run: (d) => terminalSuggestions.get(activePanel(d)!.id)?.(),
});
shortcut("settings", tr("builtin.settings"), Settings2);
const settingsTab = (tab: Parameters<typeof askSettingsTab>[0]) => (d: Deps) => { d.wb.runShortcut("settings"); askSettingsTab(tab); };
define({ id: "settings.keys", title: tr("builtin.settings_shortcuts"), category: tr("builtin.settings"), icon: Keyboard, run: settingsTab("keys") });
define({ id: "settings.keybindingsFile", title: tr("builtin.open_keybindings_json"), category: tr("builtin.settings"), icon: FileJson, run: (d) => invoke("open_keybindings").catch(d.fail) });
define({ id: "settings.updates", title: tr("builtin.check_for_updates"), category: tr("builtin.settings"), icon: CircleArrowUp, run: (d) => { settingsTab("updates")(d); return updateCore.check().catch(() => {}); } });
define({ id: "settings.security", title: tr("builtin.settings_security"), category: tr("builtin.settings"), icon: ShieldCheck, run: settingsTab("security") });
shortcut("pluginsPanel", tr("builtin.settings"), Package);
shortcut("help", tr("builtin.settings"), CircleQuestionMark);
define({ id: "help.diagnostics", title: tr("builtin.create_a_diagnostic_bundle"), category: tr("builtin.settings"), icon: FileSearch, run: () => window.dispatchEvent(new Event("absinthe:diagnostics")) });
define({ id: "help.logs", title: tr("builtin.open_the_logs_folder"), category: tr("builtin.settings"), icon: FolderOpen, run: (d) => invoke("logs_open_folder").catch(d.fail) });
define({ id: "view.files", title: tr("builtin.explorer"), category: tr("builtin.view"), icon: Files, run: (d) => d.wb.showPanel("files") });
shortcut("searchPanel", tr("builtin.search"), Search);
shortcut("depsPanel", tr("builtin.view"), Package);
shortcut("dockerPanel", tr("builtin.view"), Container);
shortcut("dbPanel", tr("builtin.view"), Database);
define({
  id: "db.console", title: tr("builtin.databases_new_sql_console"), category: tr("builtin.databases"), icon: Database,
  run: (d) => { d.wb.showPanel("dbExplorer"); return dbApi.consoleOpen(d.wb.windowLabel, null).catch(d.fail); },
});
define({
  id: "deps.check", title: tr("builtin.dependencies_check_for_updates"), category: tr("builtin.dependencies"), icon: CloudDownload, when: () => !restricted(),
  run: (d) => { d.wb.showPanel("dependencies"); return depsCore.check(d.wb.windowLabel).catch(d.fail); },
});
shortcut("problems", tr("builtin.view"), CircleAlert);
define({ id: "view.output", title: tr("builtin.language_server_output"), category: tr("builtin.view"), icon: ScrollText, run: (d) => d.wb.showPanel("output") });
define({ id: "view.routes", title: tr("builtin.next_js_routes"), category: tr("builtin.view"), icon: Route, run: (d) => d.wb.showPanel("routes") });
define({ id: "view.debug", title: tr("builtin.run_and_debug"), category: tr("builtin.view"), icon: Bug, run: (d) => d.wb.showPanel("debug") });
define({ id: "view.debugConsole", title: tr("builtin.debug_console"), category: tr("builtin.view"), icon: PanelBottom, run: (d) => d.wb.showPanel("debugConsole") });
define({ id: "view.cargo", title: tr("builtin.cargo_panel"), category: tr("builtin.view"), icon: Hammer, when: cargoProject, run: (d) => d.wb.showPanel("cargo") });
// Langage (the active editor's servers; Alt+Entrée's list also has the quick actions, in every editor)
// Completion has the language's own sources and snippets without a server; the signature needs one.
for (const [id, icon] of [["quickFix", Wand], ["completion", TextCursorInput], ["signature", Parentheses], ["rename", Pencil], ["definition", Crosshair], ["references", Link], ["format", AlignLeft]] as const) {
  define({ id: `lsp.${id}`, category: tr("builtin.language"), shortcut: id, icon, when: id === "quickFix" || id === "completion" ? inEditor : (_, d) => hasServers(d), run: (d) => activeEditor(d)?.lsp(id) });
}
// Cargo (« Valider » is also Slint's: `cargo check` of the project)
shortcut("cargoBuild", "Cargo", Hammer, cargoProject);
const cargo = (command: "check" | "clippy") => (d: Deps) => {
  d.wb.showPanel("cargo");
  if (command === "check") buildWithCargo(d.wb.windowLabel, d.fail, "check");
  else void core.cargoRun(d.wb.windowLabel, "clippy").catch((e) => { if (!String(e).includes(tr("builtin.already_running"))) d.fail(e); });
};
define({ id: "cargo.check", title: tr("builtin.validate_cargo_check"), category: "Cargo", icon: Wrench, when: (ctx) => cargoProject(ctx) || Boolean(ctx.file && isSlint(ctx.file)), run: cargo("check") });
define({ id: "cargo.clippy", title: tr("builtin.check_with_clippy"), category: "Cargo", icon: ShieldCheck, when: cargoProject, run: cargo("clippy") });
define({ id: "cargo.stop", title: tr("builtin.stop_cargo"), category: "Cargo", icon: OctagonX, when: cargoProject, run: (d) => core.cargoStop(d.wb.windowLabel).catch(d.fail) });
// Débogage
const session = () => Boolean(current(debugView()));
const stopped = () => debugView().active != null;
define({ id: "debug.start", category: tr("builtin.debug"), shortcut: "debugStart", icon: Bug, run: (d) => d.debug.debugOrContinue() });
define({ id: "debug.run", category: tr("builtin.debug"), shortcut: "debugRun", icon: Play, when: () => !session(), run: (d) => d.debug.debugOrContinue(true) });
define({ id: "debug.stop", category: tr("builtin.debug"), shortcut: "debugStop", icon: Square, when: session, run: (d) => d.debug.stop() });
define({ id: "debug.pause", category: tr("builtin.debug"), shortcut: "debugPause", icon: Pause, when: () => session() && !stopped(), run: (d) => d.debug.pause() });
define({ id: "debug.stepOver", category: tr("builtin.debug"), shortcut: "stepOver", icon: Redo2, when: stopped, run: (d) => d.debug.step("next") });
define({ id: "debug.stepInto", category: tr("builtin.debug"), shortcut: "stepInto", icon: ArrowDownToDot, when: stopped, run: (d) => d.debug.step("stepIn") });
define({ id: "debug.stepOut", category: tr("builtin.debug"), shortcut: "stepOut", icon: ArrowUpFromDot, when: stopped, run: (d) => d.debug.step("stepOut") });
// Git: the panel's writes (`useRunOp`: the same confirmations), in a repository.
const repo = (_: Ctx, d: Deps) => Boolean(d.gitView.info?.status);
shortcut("gitPanel", "Git", GitBranch);
define({ id: "git.history", category: "Git", shortcut: "gitHistory", icon: History, run: (d) => { setHistoryPath(null); d.wb.runShortcut("gitHistory"); } });
define({
  id: "git.commit", title: tr("builtin.git_commit_staged_files"), category: "Git", icon: GitCommitHorizontal,
  when: (ctx, d) => repo(ctx, d) && groups(d.gitView.info!.status!.entries).staged.length > 0,
  run: async (d) => {
    const message = await d.dialogs.prompt({ title: tr("builtin.commit_staged_files"), label: "Message", confirmLabel: "Commit" });
    if (!message?.trim()) return;
    // Same rule as the panel's commit box: errors in « Problèmes » hold the commit unless confirmed.
    const errors = countProblems(diagnosticsStore, d.wb.workspace.root).error;
    if (errors > 0) {
      const ok = await d.dialogs.confirm({
        title: tr("builtin.commit_despite_errors"),
        body: trn("builtin.errors_body", errors),
        confirmLabel: tr("builtin.commit_anyway"),
        destructive: true,
      });
      if (ok !== true) return;
    }
    await d.git({ kind: "commit", message, amend: false, signOff: false });
  },
});
define({ id: "git.fetch", title: "Git : fetch", category: "Git", icon: Download, when: repo, run: (d) => d.git({ kind: "fetch", remote: null, prune: false }) });
define({ id: "git.pull", title: "Git : pull", category: "Git", icon: ArrowDown, when: repo, run: (d) => d.git({ kind: "pull", remote: null, strategy: null }) });
define({ id: "git.push", title: "Git : push", category: "Git", icon: ArrowUp, when: repo, run: (d) => d.git({ kind: "push", remote: null, setUpstream: false, forceWithLease: settings().gitForceWithLease }) });
define({ id: "git.stash", title: "Git : stash", category: "Git", icon: Archive, when: repo, run: (d) => d.git({ kind: "stashPush", message: null, includeUntracked: false, paths: [] }) });
define({
  id: "git.branch", title: tr("builtin.git_new_branch"), category: "Git", icon: GitBranchPlus, when: repo,
  run: async (d) => {
    const name = await d.dialogs.prompt({ title: tr("builtin.new_branch"), label: tr("builtin.name"), confirmLabel: tr("builtin.create_and_switch") });
    if (name) await d.git({ kind: "checkout", target: "HEAD", create: name });
  },
});
define({ id: "git.output", title: tr("builtin.open_git_output"), category: "Git", icon: Braces, when: repo, run: (d) => { selectOutput(GIT_OUTPUT); d.wb.showPanel("output"); } });
// Tâches: the run island's chosen one (its ▶), the last one started (its ■).
const chosenTask = () => {
  const v = projectView();
  const items = runItems(v.profile, v.runs);
  const choice = resolveChoice(v.chosen, items, debugView().configs.map((c) => c.name));
  return choice?.kind === "task" ? items.find((i) => i.id === choice.id) : undefined;
};
const runningTask = () => [...projectView().tasks].reverse().find((t) => t.running);
define({ id: "task.run", category: tr("builtin.tasks"), shortcut: "runTask", icon: Play, when: () => Boolean(chosenTask()), run: (d) => d.tasks.run(chosenTask()!) });
define({ id: "task.stop", category: tr("builtin.tasks"), shortcut: "stopTask", icon: Square, when: () => Boolean(runningTask()), run: (d) => d.tasks.stop(runningTask()!.task) });
// Agents (conception phase 4 §10, preflight F26); « Nouvelle session <agent> » per agent of the table, below.
shortcut("agentsDashboard", "Agents", Sparkles);
shortcut("askAgent", "Agents", MessageSquarePlus);
define({
  id: "agents.fixErrors", title: tr("builtin.agents_fix_project_errors"), category: "Agents", icon: Sparkles,
  when: (_, d) => !restricted() && groupProblems(diagnosticsStore, d.wb.workspace.root, { error: true, warning: false, info: false, text: "" }).length > 0,
  run: (d) => {
    const files = groupProblems(diagnosticsStore, d.wb.workspace.root, { error: true, warning: false, info: false, text: "" });
    return fixWithAgent(d.dialogs, d.wb.windowLabel, d.wb.workspace, files.flatMap((f) => f.problems.map((p) => ({ path: f.path, diagnostic: p.diagnostic }))), () => d.wb.showPanel("agentConversation")).catch(d.fail);
  },
});
// Alt+Entrée's list, under the diagnostics of the cursor (the error card's own button is the same action).
define({
  id: "agents.fixHere", title: tr("builtin.ask_the_agent_to_fix"), category: "Agents", icon: Sparkles, quick: true,
  when: (ctx) => !restricted() && Boolean(ctx.file && ctx.diagnostics?.length),
  run: (d, ctx) => fixWithAgent(d.dialogs, d.wb.windowLabel, d.wb.workspace, (ctx.diagnostics ?? []).map((diagnostic) => ({ path: ctx.file!, diagnostic })), () => d.wb.showPanel("agentConversation")).catch(d.fail),
});
define({ id: "agents.layout", title: tr("builtin.agents_agents_layout_sessions_conversation"), category: "Agents", icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && applyPreset(d.wb.dock, d.wb.windowLabel, "agents").catch(d.fail) });
define({ id: "agents.layoutCode", title: tr("builtin.agents_code_layout"), category: "Agents", icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && applyPreset(d.wb.dock, d.wb.windowLabel, "code").catch(d.fail) });
// The session the conversation shows (also in its header's buttons and menus: preflight M10).
define({ id: "agents.rename", title: tr("builtin.agents_rename_session"), category: "Agents", icon: Pencil, when: () => Boolean(shownSession()), run: (d) => renameSession(d.dialogs, d.fail, shownSession()!) });
define({ id: "agents.stop", title: tr("builtin.agents_stop_session"), category: "Agents", icon: Square, when: () => Boolean(shownSession() && canStop(shownSession()!)), run: (d) => stopSession(d.fail, shownSession()!) });
define({ id: "agents.resume", title: tr("builtin.agents_resume_session"), category: "Agents", icon: Play, when: () => Boolean(shownSession() && canResume(shownSession()!)), run: (d) => resumeSession(d.fail, shownSession()!) });
define({ id: "agents.continue", title: tr("builtin.agents_new_session_with_this"), category: "Agents", icon: GitFork, when: () => Boolean(shownSession()), run: (d) => continueInNewSession(d.dialogs, d.fail, shownSession()!, () => d.wb.showPanel("agentConversation")) });
define({ id: "agents.close", title: tr("builtin.agents_close_session"), category: "Agents", icon: X, when: () => Boolean(shownSession()), run: (d) => closeSession(d.dialogs, d.fail, shownSession()!) });

/** « Retirer la confiance »: when the project is trusted through a parent folder, that folder goes too, and every
 * project in it: said first. */
async function untrust(d: Deps) {
  const root = d.wb.workspace.root;
  const others = (projectView().trust?.covering ?? []).filter((p) => p.toLowerCase() !== root.toLowerCase());
  if (others.length) {
    const ok = await d.dialogs.confirm({
      title: tr("builtin.also_remove_trust_from_these"),
      body: tr("builtin.this_project_is_trusted_through", { value: others.join(", "), value2: others.length > 1 ? tr("builtin.these_folders") : tr("builtin.this_folder") }),
      confirmLabel: tr("builtin.remove_trust"),
      destructive: true,
    });
    if (ok !== true) return;
  }
  await core.projectTrustRevoke(root).catch(d.fail);
}

/** Gives the commands this window's actions (rendered once, inside the workbench). */
export function BuiltinCommands(): null {
  const current: Deps = {
    wb: useWorkbench(), debug: useDebugActions(), tasks: useRunActions(), git: useRunOp(), gitView: useGit(), dialogs: useDialogs(), fail: useFail(),
  };
  // Read when a command runs: the latest render's. Set again by each commit's effect (StrictMode unmounts and mounts
  // effects once more: a cleanup alone would leave it empty), cleared when the workbench goes.
  deps = current;
  // « Nouvelle session <agent> »: the agents of the table, once read (a session runs the project's code: trusted only).
  const specs = useAgentSpecs();
  useEffect(() => {
    const offs = specs.map((s) => registerCommand({
      id: `agents.new.${s.id}`, title: tr("builtin.new_session", { name: s.name }), category: "Agents", icon: Sparkles,
      when: () => deps !== null && !restricted(),
      run: () => void (deps && startSession(deps.dialogs, deps.wb.workspace.id, s.id).then((id) => id && deps?.wb.showPanel("agentConversation"))),
    }));
    return () => offs.forEach((off) => off());
  }, [specs]);
  useEffect(() => {
    deps = current;
    // The quick actions' window side: a detected script (its task), a selection against the clipboard.
    const offQuick = setQuickWindow({
      runTask: (id) => {
        const item = runItems(projectView().profile, projectView().runs).find((i) => i.id === id);
        if (item) void current.tasks.run(item);
      },
      compareWithClipboard: (text) => void navigator.clipboard.readText().then(
        (clip) => core.openDiff(current.wb.windowLabel, { kind: "text", label: tr("builtin.clipboard"), text: clip }, { kind: "text", label: tr("builtin.selection"), text })
          .then((p) => current.wb.dock?.getPanel(p.id)?.api.setActive()),
      ).catch(current.fail),
      updateDependency: (dep, to) => void runDepAction(
        { windowLabel: current.wb.windowLabel, dialogs: current.dialogs, dock: current.wb.dock, fail: current.fail }, dep.manager, dep.dir, { kind: "update", name: dep.name, to, table: dep.kind },
      ),
    });
    return () => { offQuick(); if (deps === current) deps = null; };
  });
  return null;
}

/** A menu entry for command `id`: the registry's title and keys (`label`: `useShortcutLabel()`) and icon;
 * `onSelect` by default runs the command in `ctx`. `blocked`: disabled by restricted mode. */
export function commandEntry(id: string, label: (s: ShortcutId) => string, opts: { ctx?: Ctx; onSelect?: () => void; disabled?: boolean; blocked?: boolean } = {}): MenuEntry {
  const c = getCommand(id)!;
  return {
    type: "item", key: id, icon: c.icon, label: blockedLabel(c.title, !!opts.blocked), shortcut: c.shortcut && label(c.shortcut), disabled: opts.disabled || opts.blocked,
    onSelect: opts.onSelect ?? (() => void c.run(opts.ctx ?? { windowLabel: deps?.wb.windowLabel ?? "" })),
  };
}
