import { useEffect } from "react";
import { useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import { toggleComment } from "@codemirror/commands";
import {
  AlignLeft, AppWindow, Archive, ArrowDown, ArrowDownToDot, ArrowDownToLine, ArrowLeft, ArrowRight, ArrowUp, ArrowUpFromDot, Braces, Bug,
  CircleAlert, CircleArrowUp, CircleDot, CloudDownload, Container, Columns2, Database, Command as CommandIcon, Copy, CopyX, Crosshair, Download, Eye, FileJson, FileSearch, Files, FolderOpen, FolderX,
  GitBranch, GitBranchPlus, GitFork, GitCommitHorizontal, Hammer, History, House, Keyboard, LayoutDashboard, Link, ListTree, MessageSquareCode, OctagonX,
  MessageSquarePlus, Package, PanelBottom, Pause, Pencil, Play, Redo2, Route, Rows2, Save, ScrollText, Search, Settings2, ShieldCheck, ShieldOff, Sparkles, Square, SquareArrowOutUpRight,
  SquareTerminal, Wand, Wrench, X, XSquare,
} from "lucide-react";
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
shortcut("save", "Fichier", Save, inFile);
shortcut("find", "Fichier", Search, inFile);
define({ id: "file.goToLine", category: "Fichier", shortcut: "goToLine", icon: ArrowDownToLine, when: inFile, run: (d) => d.wb.openPalette("all", ":") });
define({ id: "file.quickOpen", category: "Fichier", shortcut: "quickOpen", icon: FileSearch, run: (d) => d.wb.openPalette("files") });
define({ id: "palette.commands", category: "Palette", shortcut: "commands", icon: CommandIcon, run: (d) => d.wb.openPalette("commands") });
shortcut("preview", "Fichier", Eye, (ctx) => Boolean(ctx.file && (isMarkdown(ctx.file) || isSlint(ctx.file))));
define({ id: "file.reveal", title: "Afficher dans l’explorateur de l’IDE", category: "Fichier", icon: ListTree, when: inFile, run: (d, ctx) => d.wb.revealFile(ctx.file!) });
define({ id: "file.revealOs", title: "Afficher dans l’explorateur du système", category: "Fichier", icon: FolderOpen, when: inFile, run: (d, ctx) => core.revealPath(d.wb.workspace.id, ctx.file!).catch(d.fail) });
define({ id: "file.copyPath", title: "Copier le chemin du fichier", category: "Fichier", icon: Copy, when: inFile, run: (d, ctx) => copyText(ctx.file!, d.fail) });
define({
  id: "editor.toggleComment", category: "Éditeur", shortcut: "toggleComment", icon: MessageSquareCode, when: inEditor,
  run: (d) => { const v = activeEditor(d)!.view!; v.focus(); toggleComment(v); },
});
define({
  id: "editor.toggleBreakpoint", category: "Débogage", shortcut: "toggleBreakpoint", icon: CircleDot, when: inEditor,
  run: (d, ctx) => {
    const v = activeEditor(d)!.view!;
    return core.debugToggleBreakpoint(d.wb.windowLabel, ctx.file!, v.state.doc.lineAt(v.state.selection.main.head).number).catch(d.fail);
  },
});
// Onglets, projet, fenêtres
shortcut("closeTab", "Onglets", X);
shortcut("nextTab", "Onglets", ArrowRight);
shortcut("prevTab", "Onglets", ArrowLeft);
const hasTab = (_: Ctx, d: Deps) => Boolean(activePanel(d));
define({ id: "tab.splitRight", title: "Diviser à droite", category: "Onglets", icon: Columns2, when: hasTab, run: (d) => splitPanel(d.wb.dock!, d.wb.windowLabel, activePanel(d)!, "right").catch(d.fail) });
define({ id: "tab.splitBelow", title: "Diviser vers le bas", category: "Onglets", icon: Rows2, when: hasTab, run: (d) => splitPanel(d.wb.dock!, d.wb.windowLabel, activePanel(d)!, "below").catch(d.fail) });
define({ id: "tab.detach", title: "Détacher dans une nouvelle fenêtre", category: "Onglets", icon: SquareArrowOutUpRight, when: hasTab, run: (d) => detachPanel(d.wb.windowLabel, activePanel(d)!.id).catch(d.fail) });
define({
  id: "tab.closeOthers", title: "Fermer les autres onglets", category: "Onglets", icon: CopyX, when: (_, d) => (activePanel(d)?.group.panels.length ?? 0) > 1,
  run: (d) => { const p = activePanel(d)!; closePanels(d.wb.dock!, d.wb.windowLabel, p.group.panels.filter((o) => o.id !== p.id).map((o) => o.id), d.dialogs); },
});
define({ id: "tab.closeAll", title: "Fermer tous les onglets", category: "Onglets", icon: XSquare, when: hasTab, run: (d) => closePanels(d.wb.dock!, d.wb.windowLabel, activePanel(d)!.group.panels.map((o) => o.id), d.dialogs) });
shortcut("openProject", "Projet", FolderOpen);
define({ id: "project.close", title: "Fermer le projet", category: "Projet", icon: FolderX, run: (d) => closeProjectAsking(d.wb.windowLabel, d.dialogs) });
// Confiance (conception phase 3 §12): the banner's and the status bar badge's choice, and the way back.
define({ id: "project.trust", title: "Faire confiance au projet", category: "Projet", icon: ShieldCheck, when: () => restricted(), run: (d) => core.projectTrustGrant(d.wb.workspace.root).catch(d.fail) });
define({ id: "project.untrust", title: "Retirer la confiance", category: "Projet", icon: ShieldOff, when: () => projectView().trust?.trusted === true, run: (d) => untrust(d) });
define({ id: "project.resetLayout", title: "Réinitialiser la disposition", category: "Projet", icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && resetLayout(d.wb.dock, d.wb.windowLabel) });
define({ id: "window.home", title: "Ouvrir l’accueil", category: "Fenêtre", icon: House, run: () => core.openHomeWindow() });
shortcut("newWindow", "Fenêtre", AppWindow);
// Terminal, réglages, affichage
shortcut("newTerminal", "Terminal", SquareTerminal);
define({
  id: "terminal.suggest", category: "Terminal", shortcut: "terminalSuggest", icon: SquareTerminal,
  when: (_, d) => settings().terminalSuggestions && terminalSuggestions.has(activePanel(d)?.id ?? ""), run: (d) => terminalSuggestions.get(activePanel(d)!.id)?.(),
});
shortcut("settings", "Réglages", Settings2);
const settingsTab = (tab: Parameters<typeof askSettingsTab>[0]) => (d: Deps) => { d.wb.runShortcut("settings"); askSettingsTab(tab); };
define({ id: "settings.keys", title: "Réglages › Raccourcis", category: "Réglages", icon: Keyboard, run: settingsTab("keys") });
define({ id: "settings.keybindingsFile", title: "Ouvrir keybindings.json", category: "Réglages", icon: FileJson, run: (d) => invoke("open_keybindings").catch(d.fail) });
define({ id: "settings.updates", title: "Rechercher les mises à jour", category: "Réglages", icon: CircleArrowUp, run: (d) => { settingsTab("updates")(d); return updateCore.check().catch(() => {}); } });
define({ id: "settings.security", title: "Réglages › Sécurité", category: "Réglages", icon: ShieldCheck, run: settingsTab("security") });
define({ id: "settings.plugins", title: "Réglages › Plugins", category: "Réglages", icon: Package, run: settingsTab("plugins") });
define({ id: "help.diagnostics", title: "Créer un paquet de diagnostic", category: "Réglages", icon: FileSearch, run: () => window.dispatchEvent(new Event("absinthe:diagnostics")) });
define({ id: "help.logs", title: "Ouvrir le dossier des journaux", category: "Réglages", icon: FolderOpen, run: (d) => invoke("logs_open_folder").catch(d.fail) });
define({ id: "view.files", title: "Explorateur", category: "Affichage", icon: Files, run: (d) => d.wb.showPanel("files") });
shortcut("searchPanel", "Recherche", Search);
shortcut("depsPanel", "Affichage", Package);
shortcut("dockerPanel", "Affichage", Container);
shortcut("dbPanel", "Affichage", Database);
define({
  id: "db.console", title: "Bases de données : nouvelle console SQL", category: "Bases de données", icon: Database,
  run: (d) => { d.wb.showPanel("dbExplorer"); return dbApi.consoleOpen(d.wb.windowLabel, null).catch(d.fail); },
});
define({
  id: "deps.check", title: "Dépendances : vérifier les mises à jour", category: "Dépendances", icon: CloudDownload, when: () => !restricted(),
  run: (d) => { d.wb.showPanel("dependencies"); return depsCore.check(d.wb.windowLabel).catch(d.fail); },
});
shortcut("problems", "Affichage", CircleAlert);
define({ id: "view.output", title: "Sortie des serveurs de langage", category: "Affichage", icon: ScrollText, run: (d) => d.wb.showPanel("output") });
define({ id: "view.routes", title: "Routes Next.js", category: "Affichage", icon: Route, run: (d) => d.wb.showPanel("routes") });
define({ id: "view.debug", title: "Exécuter et déboguer", category: "Affichage", icon: Bug, run: (d) => d.wb.showPanel("debug") });
define({ id: "view.debugConsole", title: "Console de débogage", category: "Affichage", icon: PanelBottom, run: (d) => d.wb.showPanel("debugConsole") });
define({ id: "view.cargo", title: "Panneau Cargo", category: "Affichage", icon: Hammer, when: cargoProject, run: (d) => d.wb.showPanel("cargo") });
// Langage (the active editor's servers; Alt+Entrée's list also has the quick actions, in every editor)
for (const [id, icon] of [["quickFix", Wand], ["rename", Pencil], ["definition", Crosshair], ["references", Link], ["format", AlignLeft]] as const) {
  define({ id: `lsp.${id}`, category: "Langage", shortcut: id, icon, when: id === "quickFix" ? inEditor : (_, d) => hasServers(d), run: (d) => activeEditor(d)?.lsp(id) });
}
// Cargo (« Valider » is also Slint's: `cargo check` of the project)
shortcut("cargoBuild", "Cargo", Hammer, cargoProject);
const cargo = (command: "check" | "clippy") => (d: Deps) => {
  d.wb.showPanel("cargo");
  if (command === "check") buildWithCargo(d.wb.windowLabel, d.fail, "check");
  else void core.cargoRun(d.wb.windowLabel, "clippy").catch((e) => { if (!String(e).includes("déjà en cours")) d.fail(e); });
};
define({ id: "cargo.check", title: "Valider (cargo check)", category: "Cargo", icon: Wrench, when: (ctx) => cargoProject(ctx) || Boolean(ctx.file && isSlint(ctx.file)), run: cargo("check") });
define({ id: "cargo.clippy", title: "Vérifier avec Clippy", category: "Cargo", icon: ShieldCheck, when: cargoProject, run: cargo("clippy") });
define({ id: "cargo.stop", title: "Arrêter Cargo", category: "Cargo", icon: OctagonX, when: cargoProject, run: (d) => core.cargoStop(d.wb.windowLabel).catch(d.fail) });
// Débogage
const session = () => Boolean(current(debugView()));
const stopped = () => debugView().active != null;
define({ id: "debug.start", category: "Débogage", shortcut: "debugStart", icon: Bug, run: (d) => d.debug.debugOrContinue() });
define({ id: "debug.run", category: "Débogage", shortcut: "debugRun", icon: Play, when: () => !session(), run: (d) => d.debug.debugOrContinue(true) });
define({ id: "debug.stop", category: "Débogage", shortcut: "debugStop", icon: Square, when: session, run: (d) => d.debug.stop() });
define({ id: "debug.pause", category: "Débogage", shortcut: "debugPause", icon: Pause, when: () => session() && !stopped(), run: (d) => d.debug.pause() });
define({ id: "debug.stepOver", category: "Débogage", shortcut: "stepOver", icon: Redo2, when: stopped, run: (d) => d.debug.step("next") });
define({ id: "debug.stepInto", category: "Débogage", shortcut: "stepInto", icon: ArrowDownToDot, when: stopped, run: (d) => d.debug.step("stepIn") });
define({ id: "debug.stepOut", category: "Débogage", shortcut: "stepOut", icon: ArrowUpFromDot, when: stopped, run: (d) => d.debug.step("stepOut") });
// Git: the panel's writes (`useRunOp`: the same confirmations), in a repository.
const repo = (_: Ctx, d: Deps) => Boolean(d.gitView.info?.status);
shortcut("gitPanel", "Git", GitBranch);
define({ id: "git.history", category: "Git", shortcut: "gitHistory", icon: History, run: (d) => { setHistoryPath(null); d.wb.runShortcut("gitHistory"); } });
define({
  id: "git.commit", title: "Git : commit des fichiers indexés…", category: "Git", icon: GitCommitHorizontal,
  when: (ctx, d) => repo(ctx, d) && groups(d.gitView.info!.status!.entries).staged.length > 0,
  run: async (d) => {
    const message = await d.dialogs.prompt({ title: "Commit des fichiers indexés", label: "Message", confirmLabel: "Commit" });
    if (!message?.trim()) return;
    // Same rule as the panel's commit box: errors in « Problèmes » hold the commit unless confirmed.
    const errors = countProblems(diagnosticsStore, d.wb.workspace.root).error;
    if (errors > 0) {
      const ok = await d.dialogs.confirm({
        title: "Commiter malgré les erreurs ?",
        body: `${errors} erreur${errors > 1 ? "s" : ""} dans le projet (voir « Problèmes »).`,
        confirmLabel: "Commiter quand même",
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
  id: "git.branch", title: "Git : nouvelle branche…", category: "Git", icon: GitBranchPlus, when: repo,
  run: async (d) => {
    const name = await d.dialogs.prompt({ title: "Nouvelle branche", label: "Nom", confirmLabel: "Créer et basculer" });
    if (name) await d.git({ kind: "checkout", target: "HEAD", create: name });
  },
});
define({ id: "git.output", title: "Ouvrir la sortie Git", category: "Git", icon: Braces, when: repo, run: (d) => { selectOutput(GIT_OUTPUT); d.wb.showPanel("output"); } });
// Tâches: the run island's chosen one (its ▶), the last one started (its ■).
const chosenTask = () => {
  const v = projectView();
  const items = runItems(v.profile, v.runs);
  const choice = resolveChoice(v.chosen, items, debugView().configs.map((c) => c.name));
  return choice?.kind === "task" ? items.find((i) => i.id === choice.id) : undefined;
};
const runningTask = () => [...projectView().tasks].reverse().find((t) => t.running);
define({ id: "task.run", category: "Tâches", shortcut: "runTask", icon: Play, when: () => Boolean(chosenTask()), run: (d) => d.tasks.run(chosenTask()!) });
define({ id: "task.stop", category: "Tâches", shortcut: "stopTask", icon: Square, when: () => Boolean(runningTask()), run: (d) => d.tasks.stop(runningTask()!.task) });
// Agents (conception phase 4 §10, preflight F26); « Nouvelle session <agent> » per agent of the table, below.
shortcut("agentsDashboard", "Agents", Sparkles);
shortcut("askAgent", "Agents", MessageSquarePlus);
define({
  id: "agents.fixErrors", title: "Agents : corriger les erreurs du projet", category: "Agents", icon: Sparkles,
  when: (_, d) => !restricted() && groupProblems(diagnosticsStore, d.wb.workspace.root, { error: true, warning: false, info: false, text: "" }).length > 0,
  run: (d) => {
    const files = groupProblems(diagnosticsStore, d.wb.workspace.root, { error: true, warning: false, info: false, text: "" });
    return fixWithAgent(d.dialogs, d.wb.windowLabel, d.wb.workspace, files.flatMap((f) => f.problems.map((p) => ({ path: f.path, diagnostic: p.diagnostic }))), () => d.wb.showPanel("agentConversation")).catch(d.fail);
  },
});
// Alt+Entrée's list, under the diagnostics of the cursor (the error card's own button is the same action).
define({
  id: "agents.fixHere", title: "Demander à l’agent de corriger", category: "Agents", icon: Sparkles, quick: true,
  when: (ctx) => !restricted() && Boolean(ctx.file && ctx.diagnostics?.length),
  run: (d, ctx) => fixWithAgent(d.dialogs, d.wb.windowLabel, d.wb.workspace, (ctx.diagnostics ?? []).map((diagnostic) => ({ path: ctx.file!, diagnostic })), () => d.wb.showPanel("agentConversation")).catch(d.fail),
});
define({ id: "agents.layout", title: "Agents : disposition Agents (sessions, conversation, réglages)", category: "Agents", icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && applyPreset(d.wb.dock, d.wb.windowLabel, "agents").catch(d.fail) });
define({ id: "agents.layoutCode", title: "Agents : disposition Code", category: "Agents", icon: LayoutDashboard, when: (_, d) => Boolean(d.wb.dock), run: (d) => d.wb.dock && applyPreset(d.wb.dock, d.wb.windowLabel, "code").catch(d.fail) });
// The session the conversation shows (also in its header's buttons and menus: preflight M10).
define({ id: "agents.rename", title: "Agents : renommer la session", category: "Agents", icon: Pencil, when: () => Boolean(shownSession()), run: (d) => renameSession(d.dialogs, d.fail, shownSession()!) });
define({ id: "agents.stop", title: "Agents : arrêter la session", category: "Agents", icon: Square, when: () => Boolean(shownSession() && canStop(shownSession()!)), run: (d) => stopSession(d.fail, shownSession()!) });
define({ id: "agents.resume", title: "Agents : reprendre la session", category: "Agents", icon: Play, when: () => Boolean(shownSession() && canResume(shownSession()!)), run: (d) => resumeSession(d.fail, shownSession()!) });
define({ id: "agents.continue", title: "Agents : nouvelle session avec le contexte de celle-ci", category: "Agents", icon: GitFork, when: () => Boolean(shownSession()), run: (d) => continueInNewSession(d.dialogs, d.fail, shownSession()!, () => d.wb.showPanel("agentConversation")) });
define({ id: "agents.close", title: "Agents : clore la session", category: "Agents", icon: X, when: () => Boolean(shownSession()), run: (d) => closeSession(d.dialogs, d.fail, shownSession()!) });

/** « Retirer la confiance »: when the project is trusted through a parent folder, that folder goes too, and every
 * project in it: said first. */
async function untrust(d: Deps) {
  const root = d.wb.workspace.root;
  const others = (projectView().trust?.covering ?? []).filter((p) => p.toLowerCase() !== root.toLowerCase());
  if (others.length) {
    const ok = await d.dialogs.confirm({
      title: "Retirer aussi la confiance de ces dossiers ?",
      body: `Ce projet est de confiance par ${others.join(", ")}. Le retirer retire aussi tous les projets de ${others.length > 1 ? "ces dossiers" : "ce dossier"}.`,
      confirmLabel: "Retirer la confiance",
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
      id: `agents.new.${s.id}`, title: `Nouvelle session ${s.name}`, category: "Agents", icon: Sparkles,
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
        (clip) => core.openDiff(current.wb.windowLabel, { kind: "text", label: "Presse-papiers", text: clip }, { kind: "text", label: "Sélection", text })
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
