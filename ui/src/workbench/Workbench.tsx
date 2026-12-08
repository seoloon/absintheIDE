import { useCallback, useEffect, useMemo, useRef, useState, type FunctionComponent } from "react";
import { DockviewReact, type DockviewApi, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { useDialogs } from "@coresys/cscl-ui";
import { EditorView } from "@codemirror/view";
import { core, onCore, type WindowInfo, type WorkspaceInfo } from "../lib/core";
import { Tab } from "../dock/Tab";
import { GroupActions } from "../dock/GroupActions";
import { bindWindow } from "../dock/sync";
import { bindCrossWindowDnd } from "../dock/crossWindowDnd";
import { bindToolDnd } from "../dock/toolDnd";
import { closePanelSafely } from "../dock/closePanel";
import { FileTree, revealInTree } from "../files/FileTree";
import { EditorPanel, bindDocStatus } from "../editor/EditorPanel";
import { TerminalPanel } from "../terminal/TerminalPanel";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { askSettingsTab, SettingsPanel } from "../settings/SettingsPanel";
import { MarkdownPreview } from "../markdown/MarkdownPreview";
import { ProblemsPanel } from "../lsp/ProblemsPanel";
import { OutputPanel } from "../lsp/OutputPanel";
import { buildWithCargo, CargoPanel } from "../lsp/CargoPanel";
import { RoutesPanel } from "../lsp/RoutesPanel";
import { useFail } from "../lib/clipboard";
import { openPreview } from "../markdown/openPreview";
import { Mark } from "../brand/Mark";
import { ActivityBar } from "./ActivityBar";
import { StatusBar, type WindowStatus } from "./StatusBar";
import { TitleRow } from "./TitleRow";
import { TrustBanner } from "./TrustBanner";
import { CrashBanner } from "./CrashBanner";
import { PluginHost } from "../plugins/PluginHost";
import { PluginPanel } from "../plugins/PluginPanel";
import { withBoundary } from "../lib/ErrorBoundary";
import { absintheTheme, WorkbenchContext, type WorkbenchValue } from "./context";
import { chooseAndOpenProject, confirmLoss } from "./openProject";
import { isMac, windowLeaves, type ShortcutId } from "./keymap";
import { bindShortcuts } from "./shortcuts";
import { editorCommands } from "../editor/commands";
import { DebugConsole, DebugPanel } from "../debug/DebugConsole";
import { bindDebug } from "../debug/session";
import { GitPanel } from "../git/GitPanel";
import { DiffPanel } from "../git/DiffPanel";
import { HistoryPanel } from "../git/HistoryPanel";
import { bindGit } from "../git/gitStore";
import { bindProject } from "../project/projectStore";
import { SearchPanel } from "../search/SearchPanel";
import { DependenciesPanel } from "../deps/DependenciesPanel";
import { DockerPanel } from "../docker/DockerPanel";
import { DbExplorer } from "../db/DbExplorer";
import { SqlConsole } from "../db/SqlConsole";
import { bindDeps } from "../deps/depsStore";
import { bindSearch, focusSearch } from "../search/searchStore";
import { Palette } from "../palette/Palette";
import type { Tab as PaletteTab } from "../palette/sources";
import { BuiltinCommands } from "../commands/builtin";
import { ConversationPanel } from "../agents/ConversationPanel";
import { SessionsPanel } from "../agents/SessionsPanel";
import { SessionSettingsPanel } from "../agents/SessionSettingsPanel";
import { bindAgents, requestCompose } from "../agents/agentsStore";
import type { Chip } from "../agents/contextChips";
import { tr } from "../lib/i18n.ts";

function Welcome(_: IDockviewPanelProps) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
      <Mark size={40} className="text-text-muted" />
      <p className="max-w-sm text-sm leading-relaxed text-text-muted">
        {tr("workbench.open_a_file_from_the")}
      </p>
    </div>
  );
}

const panels = {
  welcome: Welcome, files: FileTree, editor: EditorPanel, terminal: TerminalPanel, settings: SettingsPanel, markdownPreview: MarkdownPreview, plugin: PluginPanel,
  problems: ProblemsPanel, output: OutputPanel, cargo: CargoPanel, routes: RoutesPanel, debug: DebugPanel, debugConsole: DebugConsole,
  git: GitPanel, diff: DiffPanel, history: HistoryPanel, search: SearchPanel, dependencies: DependenciesPanel, docker: DockerPanel, dbExplorer: DbExplorer, sqlConsole: SqlConsole,
  agentConversation: ConversationPanel, agentSessions: SessionsPanel, agentSettings: SessionSettingsPanel,
};

const components = Object.fromEntries(Object.entries(panels).map(([k, v]) => [k, withBoundary(v as FunctionComponent<IDockviewPanelProps>)]));

const kindOf = (p: { params?: unknown }) => (p.params as { info?: { kind: { type: string } } } | undefined)?.info?.kind.type;
const isFiles = (p: { params?: unknown }) => kindOf(p) === "files";

export function Workbench({ info, workspace }: { info: WindowInfo; workspace: WorkspaceInfo }) {
  const [api, setApi] = useState<DockviewApi | null>(null);
  // Side panels shown in the window (their activity bar buttons look pressed).
  const [shown, setShown] = useState({ files: false, search: false, git: false, dependencies: false, docker: false, dbExplorer: false, routes: false, debug: false, agents: false });
  const [win, setWin] = useState<WindowStatus | null>(null);
  // The palette, when open: the tab it opened on and what was typed (`key` makes a second shortcut start afresh).
  const [palette, setPalette] = useState<{ tab: PaletteTab; text: string; key: number } | null>(null);
  const openPalette = useCallback((tab: PaletteTab = "all", text = "") => {
    performance.mark("palette-open-start");
    setPalette((p) => ({ tab, text, key: (p?.key ?? 0) + 1 }));
  }, []);
  const dialogs = useDialogs();
  // A new function each render: read through a ref, so the shortcuts are not bound again each time.
  const fail = useFail();
  const failRef = useRef(fail);
  failRef.current = fail;
  const windowLabel = info.label;

  useEffect(() => {
    if (!api) return;
    const unbind = [bindWindow(api, windowLabel, info.dock), bindCrossWindowDnd(api, windowLabel), bindToolDnd(api, windowLabel), bindDocStatus(windowLabel)];
    const visible = (type: string) => api.panels.some((p) => kindOf(p) === type && p.api.isVisible);
    // Kept when nothing changed: layout events come at each frame of a resize.
    const track = () => setShown((prev) => {
      const next = { files: visible("files"), search: visible("search"), git: visible("git"), dependencies: visible("dependencies"), docker: visible("docker"), dbExplorer: visible("dbExplorer"), routes: visible("routes"), debug: visible("debug"), agents: visible("agentConversation") };
      return (Object.keys(next) as (keyof typeof next)[]).every((k) => next[k] === prev[k]) ? prev : next;
    });
    const subs = [api.onDidAddPanel(track), api.onDidRemovePanel(track), api.onDidActivePanelChange(track), api.onDidLayoutChange(track)];
    track();
    return () => { unbind.forEach((u) => u()); subs.forEach((s) => s.dispose()); };
  }, [api, windowLabel, info.dock]);

  // Window position among the project's windows and on which screen (title bar + status bar).
  useEffect(() => {
    let alive = true;
    const tick = () => void core.windowStatus(windowLabel).then((s) => alive && setWin(s), () => {});
    tick();
    const t = setInterval(tick, 2000);
    return () => { alive = false; clearInterval(t); };
  }, [windowLabel]);

  // The core asks before closing a project (or quitting the app: no workspace) that would lose work.
  useEffect(() => {
    const off = onCore(windowLabel, async (e) => {
      if (e.type !== "confirmClose") return;
      const quitting = e.workspace === null;
      if (!(await confirmLoss(dialogs, e.dirty, e.running, quitting ? tr("workbench.quit_absinthe_anyway") : undefined))) return;
      await (e.workspace === null ? core.quitApp() : core.closeWorkspace(e.workspace, true));
    });
    return () => void off.then((f) => f());
  }, [dialogs, windowLabel]);

  const openTerminal = useCallback(() => {
    void core.openTerminal(windowLabel).then((p) => api?.getPanel(p.id)?.api.setActive());
  }, [api, windowLabel]);

  // Activity bar: show the project tree (or the routes), focus it, or hide it when it is already focused. They share
  // the side group: showing one hides the other.
  const toggle = useCallback((type: "files" | "search" | "git" | "dependencies" | "docker" | "dbExplorer" | "routes" | "debug" | "history" | "agentConversation") => {
    if (!api) return;
    const panel = api.panels.find((p) => kindOf(p) === type);
    if (!panel) void core.addPanel(windowLabel, { type }).then((p) => api.getPanel(p.id)?.api.setActive());
    else if (api.activePanel?.id === panel.id) panel.api.close();
    else panel.api.setActive();
  }, [api, windowLabel]);

  // « Git » is 300 px wide in jet-01 (the explorer 256), and so is « Rechercher » (its fields and results); the
  // dependencies' columns need 360: their side column widens when they show (never narrows).
  useEffect(() => {
    const [type, width] = shown.git ? ["git", 300] : shown.search ? ["search", 300] : shown.dependencies ? ["dependencies", 360] : [null, 0];
    const group = type ? api?.panels.find((p) => kindOf(p) === type)?.group : undefined;
    if (group && group.api.width > 0 && group.api.width < width) group.api.setSize({ width });
  }, [api, shown.git, shown.search, shown.dependencies]);

  // « Rechercher » (Ctrl+Maj+F): shown and focused, never hidden by the shortcut; the editor's selection is the pattern.
  const showSearch = useCallback(() => {
    if (!api) return;
    const dom = document.activeElement?.closest<HTMLElement>(".cm-editor");
    const view = dom ? EditorView.findFromDOM(dom) : null;
    const sel = view?.state.selection.main;
    focusSearch(view && sel && !sel.empty ? view.state.sliceDoc(sel.from, sel.to) : null);
    const panel = api.panels.find((p) => kindOf(p) === "search");
    if (panel) panel.api.setActive();
    else void core.addPanel(windowLabel, { type: "search" }).then((p) => api.getPanel(p.id)?.api.setActive());
  }, [api, windowLabel]);

  // One « Réglages », « Problèmes », « Cargo » and « Sortie » panel per window: focus it, or open it in its place.
  const showPanel = useCallback((type: "settings" | "problems" | "cargo" | "output" | "debug" | "debugConsole" | "history" | "files" | "routes" | "dependencies" | "docker" | "dbExplorer" | "agentConversation") => {
    if (!api) return;
    const existing = api.panels.find((p) => (p.params as { info?: { kind: { type: string } } } | undefined)?.info?.kind.type === type);
    if (existing) existing.api.setActive();
    else void core.addPanel(windowLabel, { type }).then((p) => api.getPanel(p.id)?.api.setActive());
  }, [api, windowLabel]);
  const openSettings = useCallback(() => showPanel("settings"), [showPanel]);

  // What the window shortcuts do (and the commands that share them).
  const runShortcut = useCallback((id: ShortcutId) => {
    if (!api) return;
    const active = api.activePanel;
    switch (id) {
      case "closeTab":
        if (active) void closePanelSafely(windowLabel, { id: active.id, title: active.api.title, close: () => active.api.close() }, dialogs);
        break;
      case "nextTab":
      case "prevTab": {
        const tabs = active?.group?.panels ?? api.panels;
        if (!tabs.length) break;
        const i = active ? tabs.indexOf(active) : -1;
        tabs[(i + (id === "nextTab" ? 1 : -1) + tabs.length) % tabs.length].api.setActive();
        break;
      }
      case "newTerminal":
        openTerminal();
        break;
      case "newWindow":
        void core.newWindow(windowLabel);
        break;
      case "openProject":
        void chooseAndOpenProject(windowLabel, true, dialogs);
        break;
      case "help":
        window.dispatchEvent(new Event("absinthe:help"));
        break;
      case "pluginsPanel":
        openSettings();
        askSettingsTab("plugins");
        break;
      case "settings":
        openSettings();
        break;
      case "problems":
        showPanel("problems");
        break;
      case "gitPanel":
        toggle("git");
        break;
      case "gitHistory":
        toggle("history");
        break;
      case "searchPanel":
        showSearch();
        break;
      case "depsPanel":
        toggle("dependencies");
        break;
      case "dockerPanel":
        toggle("docker");
        break;
      case "dbPanel":
        toggle("dbExplorer");
        break;
      case "cargoBuild":
        showPanel("cargo");
        buildWithCargo(windowLabel, (e) => failRef.current(e));
        break;
      case "preview":
        if (active) void openPreview(api, windowLabel, active);
        editorCommands(active?.id)?.slintPreview(); // nothing outside a `.slint` editor
        break;
      case "save":
        editorCommands(active?.id)?.save();
        break;
      case "find":
        editorCommands(active?.id)?.find();
        break;
      case "palette":
        openPalette("all");
        break;
      case "quickOpen":
        openPalette("files");
        break;
      case "commands":
        openPalette("commands");
        break;
      case "goToLine":
        openPalette("all", ":");
        break;
      case "agentsDashboard":
        toggle("agentConversation");
        break;
      case "askAgent": {
        // The active editor's selection (else its file) goes to the composer of the Agents panel.
        const path = (active?.params as { info?: { kind: { path?: string } } } | undefined)?.info?.kind.path;
        const view = editorCommands(active?.id)?.view;
        const sel = view?.state.selection.main;
        const chips: Chip[] = !path ? [] : view && sel && !sel.empty
          ? [{ kind: "selection", path, from: view.state.doc.lineAt(sel.from).number, to: view.state.doc.lineAt(sel.to).number, text: view.state.sliceDoc(sel.from, sel.to) }]
          : [{ kind: "file", path }];
        showPanel("agentConversation");
        requestCompose(chips);
        break;
      }
    }
  }, [api, dialogs, openPalette, openSettings, openTerminal, showPanel, showSearch, toggle, windowLabel]);

  // Window shortcuts, but those the focused element keeps (`windowLeaves`: a code editor's save and find…).
  useEffect(() => {
    if (!api) return;
    return bindShortcuts((id, e) => {
      if (windowLeaves(id, e, e.target as HTMLElement | null, isMac)) return;
      e.preventDefault();
      runShortcut(id);
    });
  }, [api, runShortcut]);

  // Agents: the core's sessions of the project, mirrored here (every window of the project shows them).
  useEffect(() => bindAgents((h) => onCore(windowLabel, h), workspace.root), [windowLabel, workspace.root]);

  // « Rechercher »: this window's searches (their results come to it alone).
  useEffect(() => bindSearch(windowLabel), [windowLabel]);

  // Git: the core's status of the project, mirrored here (activity bar, status bar, title bar, tree, panel).
  useEffect(() => bindGit(windowLabel, workspace.id), [windowLabel, workspace.id]);

  // The project's dependencies, once listed (« Dépendances », the quick action « Mettre à jour vers x.y »).
  useEffect(() => bindDeps(windowLabel, workspace.id), [windowLabel, workspace.id]);

  // The project's profile and tasks (run island, « Projet détecté », status bar).
  useEffect(() => bindProject(windowLabel, workspace.id, workspace.root), [windowLabel, workspace.id, workspace.root]);

  // Debugging: the core's sessions, mirrored here; a stop opens its file in this window (if it started it or has focus).
  const openRef = useRef<(path: string) => void>(() => {});
  useEffect(
    () => bindDebug(windowLabel, workspace.id, { root: workspace.root, openAt: (path) => openRef.current(path), fail: (e) => failRef.current(e) }),
    [windowLabel, workspace.id, workspace.root],
  );

  const value = useMemo<WorkbenchValue>(
    () => ({
      windowLabel,
      workspace,
      dock: api,
      showPanel,
      revealFile: (path) => {
        revealInTree(path);
        const files = api?.panels.find(isFiles);
        if (files) files.api.setActive();
        else void core.addPanel(windowLabel, { type: "files" }); // the new tree takes the request when it mounts
      },
      runShortcut,
      openPalette,
      openFile: (path) => {
        core.openFile(windowLabel, path).then(
          (p) => api?.getPanel(p.id)?.api.setActive(),
          (e) => void dialogs.confirm({ title: tr("workbench.cannot_open_the_file"), body: String(e), confirmLabel: tr("workbench.close"), destructive: false }),
        );
      },
    }),
    [api, dialogs, openPalette, runShortcut, showPanel, windowLabel, workspace],
  );
  openRef.current = value.openFile;
  // « Ouvrir avec Absinthe » and second launches: what is waiting for this window, now and when told.
  useEffect(() => {
    const take = () => void invoke<string[]>("take_pending_files", { window: windowLabel }).then((files) => files.forEach((f) => openRef.current(f)), () => {});
    const off = getCurrentWebviewWindow().listen("open-files", take);
    void off.then(take);
    return () => void off.then((f) => f());
  }, [windowLabel]);

  return (
    <WorkbenchContext.Provider value={value}>
      <div className="flex h-full flex-col bg-bg">
        <TitleRow windowCount={win?.windowCount ?? 1} />
        <CrashBanner />
        <TrustBanner />
        <div className="flex min-h-0 flex-1 gap-2 px-3 pt-2">
          <ActivityBar
            filesActive={shown.files} searchActive={shown.search} gitActive={shown.git} depsActive={shown.dependencies} dockerActive={shown.docker} dbActive={shown.dbExplorer} routesActive={shown.routes} debugActive={shown.debug} agentsActive={shown.agents}
            onFiles={() => toggle("files")} onSearch={() => toggle("search")} onGit={() => toggle("git")} onDeps={() => toggle("dependencies")} onDocker={() => toggle("docker")} onDb={() => toggle("dbExplorer")} onRoutes={() => toggle("routes")} onDebug={() => toggle("debug")} onAgents={() => toggle("agentConversation")} onTerminal={openTerminal} onSettings={openSettings}
          />
          <div className="min-w-0 flex-1">
            <DockviewReact
              className="h-full"
              theme={absintheTheme}
              dndStrategy="html5"
              // Resizing the window grows the editors, not the side panels (explorer has a low priority).
              proportionalLayout={false}
              components={components}
              defaultTabComponent={Tab}
              rightHeaderActionsComponent={GroupActions}
              onReady={(e: DockviewReadyEvent) => setApi(e.api)}
            />
          </div>
        </div>
        <StatusBar win={win} />
      </div>
      <BuiltinCommands />
      <PluginHost />
      {palette && <Palette key={palette.key} tab={palette.tab} text={palette.text} onClose={() => setPalette(null)} />}
    </WorkbenchContext.Provider>
  );
}
