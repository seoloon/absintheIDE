import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorState } from "@codemirror/state";
import { EditorView, closeHoverTooltips, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, selectAll, toggleComment } from "@codemirror/commands";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import { ChevronRight } from "lucide-react";
import { Button, InlineBanner, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore, revealLabel } from "../lib/core";
import { relativePath, withRootSeparator } from "../lib/paths";
import { copyText, pasteText, useFail } from "../lib/clipboard";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { cmTheme } from "./cmTheme";
import { coreCollab } from "./collab";
import { registerEditor } from "./commands";
import { docStatus, setDocStatus, subscribeDocStatus } from "./docStatus";
import { clearEditorStatus, setEditorStatus } from "./editorStatus";
import { isSlint, languageFor, languageName } from "./languages";
import { latencyProbe, summarize } from "./latency";
import { cardDiagnostic, diagnosticsExtension } from "../lsp/diagnostics";
import { diagnosticText } from "../lsp/diagnosticText";
import { diagnosticsFeed, lspClient } from "../lsp/clients";
import { formatBeforeSave, lspCommands, lspExtensions, showSlintPreview, type LspCommandId } from "../lsp/extensions";
import { formatsOnSave } from "../lib/settings";
import type { LspReport } from "../lsp/clients";
import { registerView } from "../lsp/workspace";
import { runnableCommand, runnables, runnableVerb, type Runnable } from "../lsp/runnables";
import { InstallPrompt } from "../lsp/InstallPrompt";
import { buildWithCargo } from "../lsp/CargoPanel";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMac, matchShortcut } from "../workbench/keymap";
import { breakpointsGutter } from "../debug/Breakpoints";
import { useDebugActions } from "../debug/DebugToolbar";
import { debugView, samePath } from "../debug/session";
import type { Breakpoint } from "../lib/core";

/** CodeMirror's keys, minus its Mod-/ comment: ours is bound in BINDINGS (AZERTY-safe). */
const editorKeymap = defaultKeymap.filter((k) => k.key !== "Mod-/");

/** `lsp`: the language server channel of this file, if any (opaque); `servers`: the servers behind it (`id@root`);
 * `uri`: how servers name it. */
interface Snapshot { id: number; text: string; version: number; dirty: boolean; conflict: boolean; lineEnding: string; lsp: string | null; servers: string[]; uri: string }

/** Path segments under the project root, shown above the code. */
function PathCrumbs({ root, path }: { root: string; path: string }) {
  const rel = path.startsWith(root) ? path.slice(root.length).replace(/^[\\/]/, "") : path;
  const parts = rel.split(/[\\/]/);
  return (
    <nav aria-label="Emplacement du fichier" className="flex h-8 min-w-0 shrink-0 items-center gap-1 overflow-hidden px-4 text-xs text-text-muted">
      {parts.map((p, i) => (
        <span key={i} className={`flex items-center gap-1 ${i === parts.length - 1 ? "text-text" : ""}`}>
          {i > 0 && <ChevronRight size={12} strokeWidth={1.75} className="shrink-0" />}
          <span className="truncate">{p}</span>
        </span>
      ))}
    </nav>
  );
}

export function EditorPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const { workspace, windowLabel, openFile, revealFile, dock, showPanel } = useWorkbench();
  const kind = props.params.info.kind;
  const doc = kind.type === "editor" ? kind.doc : -1;
  const path = kind.type === "editor" ? kind.path : "";
  const filePath = withRootSeparator(path, workspace.root); // for the menu's copies and reveals
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const openRef = useRef(openFile);
  openRef.current = openFile;
  const menu = useContextMenu();
  const dialogs = useDialogs();
  const dialogsRef = useRef(dialogs);
  dialogsRef.current = dialogs;
  const shortcut = useShortcutLabel();
  const fail = useFail();
  const failRef = useRef(fail);
  failRef.current = fail;
  const debug = useDebugActions();
  // ▶ of a runnable (rust-analyzer): « Exécuter » / « Tester » in a new terminal, « Déboguer » with codelldb.
  const runMenu = (e: MouseEvent, list: Runnable[]) => {
    const verbs = list.map(runnableVerb);
    // Two of the same kind on one line (a test module and a test): the server's label tells them apart.
    const label = (verb: string, i: number) => (verbs.indexOf(verbs[i]) === verbs.lastIndexOf(verbs[i]) ? verb : `${verb} : ${list[i].label}`);
    const runs = list.map((r, i): MenuEntry => ({
      type: "item", key: String(i), label: label(verbs[i], i),
      onSelect: () => {
        const { args, cwd } = runnableCommand(r);
        void core.cargoTerminal(windowLabel, args, cwd).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
      },
    }));
    const debugs = list.map((r, i): MenuEntry => ({
      type: "item", key: `d${i}`, label: label("Déboguer", i),
      onSelect: () => debug.debugCargo({ name: r.label, args: [...r.args.cargoArgs, ...(r.args.cargoExtraArgs ?? [])], executableArgs: r.args.executableArgs ?? [], cwd: r.args.cwd ?? r.args.workspaceRoot ?? null }),
    })).filter((_, i) => verbs[i] !== "Mesurer");
    menu.open(e, [...runs, ...(debugs.length ? [{ type: "separator", key: "s-debug" } as MenuEntry, ...debugs] : [])]);
  };
  // Breakpoints: a click or F9 in the gutter; right-click there: its menu.
  const toggleBreakpoint = (line: number) => void core.debugToggleBreakpoint(windowLabel, path, line).catch(fail);
  const setBreakpoints = (list: Breakpoint[]) => void core.debugSetBreakpoints(windowLabel, path, list).catch(fail);
  const fileBreakpoints = () => [...debugView().breakpoints].find(([p]) => samePath(p, path))?.[1] ?? [];
  const editCondition = async (line: number, bp: Breakpoint | undefined) => {
    const condition = await dialogs.prompt({
      title: bp ? "Condition du point d’arrêt" : "Point d’arrêt conditionnel",
      body: `Ligne ${line} : le programme s’arrête quand cette expression est vraie.`,
      label: "Expression", initialValue: bp?.condition ?? "", confirmLabel: "Appliquer",
    });
    if (condition) setBreakpoints([...fileBreakpoints().filter((b) => b.line !== line), { line, condition }]);
  };
  const breakpointMenu = (e: MouseEvent, line: number, bp: Breakpoint | undefined) => menu.open(e, bp ? [
    { type: "item", key: "remove", label: "Supprimer le point d’arrêt", shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
    { type: "item", key: "cond", label: "Modifier la condition…", onSelect: () => void editCondition(line, bp) },
    ...(bp.condition ? [{ type: "item", key: "uncond", label: "Retirer la condition", onSelect: () => setBreakpoints(fileBreakpoints().map((b) => (b.line === line ? { line } : b))) } as MenuEntry] : []),
  ] : [
    { type: "item", key: "add", label: "Ajouter un point d’arrêt", shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
    { type: "item", key: "addcond", label: "Ajouter un point d’arrêt conditionnel…", onSelect: () => void editCondition(line, undefined) },
  ]);
  const breakpointRef = useRef({ toggle: toggleBreakpoint, menu: breakpointMenu });
  breakpointRef.current = { toggle: toggleBreakpoint, menu: breakpointMenu };
  const runMenuRef = useRef(runMenu);
  runMenuRef.current = runMenu;
  const [error, setError] = useState<string | null>(null);
  const [lspError, setLspError] = useState<LspReport | null>(null);
  const [servers, setServers] = useState<string[]>([]);
  // Bumped when the core no longer has the updates this view misses: the view is rebuilt from the snapshot.
  const [epoch, setEpoch] = useState(0);
  const status = useSyncExternalStore(subscribeDocStatus, () => docStatus(doc));

  useEffect(() => {
    let view: EditorView | undefined;
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    let unregister: (() => void) | undefined;
    let unregisterView: (() => void) | undefined;
    const samples: number[] = [];
    const me = {};
    let lineEnding = "LF";
    let sync: ReturnType<typeof coreCollab> | undefined;
    const report = (v: EditorView) => {
      if (!props.api.isActive) return; // e.g. a change typed in another window
      const head = v.state.selection.main.head;
      const line = v.state.doc.lineAt(head);
      const unit = v.state.facet(indentUnit);
      setEditorStatus({
        line: line.number, col: head - line.from + 1,
        indent: unit === "\t" ? "Tabulations" : `Espaces : ${unit.length}`,
        lineEnding, language: languageName(path),
        latency: samples.length ? summarize(samples) : undefined,
      }, me);
    };
    // Local edits not yet pushed would otherwise be missing from the file (and wrongly marked saved).
    const save = () => {
      if (view && sync) {
        const [v, s] = [view, sync];
        void (formatsOnSave(path) ? formatBeforeSave(v) : Promise.resolve())
          .then(() => s.flush(v))
          .then(() => invoke("save_document", { workspace: workspace.id, doc }))
          .then(() => setError(null), (e) => setError(String(e)));
      }
      return true;
    };
    invoke<Snapshot>("open_document", { workspace: workspace.id, doc })
      .then((snap) => {
        if (cancelled || !host.current) return;
        lineEnding = snap.lineEnding;
        setServers(snap.servers);
        setDocStatus(doc, { dirty: snap.dirty, conflict: snap.conflict });
        sync = coreCollab(workspace.id, doc, snap.version, () => { if (!cancelled) setEpoch((n) => n + 1); });
        const collab = sync;
        view = new EditorView({
          parent: host.current,
          state: EditorState.create({
            doc: snap.text,
            extensions: [
              breakpointsGutter(path, (line) => breakpointRef.current.toggle(line), (e, line, bp) => breakpointRef.current.menu(e, line, bp)),
              lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
              indentOnInput(), bracketMatching(), search({ top: true }), highlightSelectionMatches(),
              keymap.of([{ key: "Mod-s", run: save, preventDefault: true }, indentWithTab, ...editorKeymap, ...historyKeymap, ...searchKeymap]),
              // « Commenter la ligne » follows its physical key in BINDINGS (CodeMirror matches characters).
              EditorView.domEventHandlers({ keydown: (e, v) => matchShortcut(e, isMac, true) === "toggleComment" && (e.preventDefault(), toggleComment(v)) }),
              ...languageFor(path), cmTheme, collab.extension, latencyProbe(samples),
              diagnosticsExtension(snap.uri, diagnosticsFeed(windowLabel), path, workspace.root, (e) => failRef.current(e)),
              snap.lsp ? lspExtensions(lspClient(windowLabel, snap.lsp, (p) => openRef.current(p)), snap.uri, snap.servers, dialogsRef.current, setLspError) : [],
              snap.servers.some((s) => s.startsWith("rust-analyzer@")) ? runnables((e, list) => runMenuRef.current(e, list)) : [],
              EditorView.updateListener.of((u) => { if (u.selectionSet || u.docChanged || u.focusChanged) report(u.view); }),
            ],
          }),
        });
        const v = view;
        viewRef.current = v;
        report(v);
        unregisterView = registerView(snap.uri, v);
        unregister = registerEditor(props.api.id, {
          save, find: () => { v.focus(); openSearchPanel(v); },
          lsp: (id) => { v.focus(); lspCommands[id](v); },
          // The shortcut says why nothing opens (the button and menus are disabled then).
          slintPreview: () => {
            if (!isSlint(path)) return;
            if (snap.servers.length) void showSlintPreview(v);
            else failRef.current("Aperçu Slint indisponible : aucun serveur slint-lsp pour ce fichier.");
          },
          servers: snap.servers,
        });
        void onCore(windowLabel, (e) => {
          if (e.type === "docChanged" && e.doc === doc) collab.pull(v);
        }).then((off) => {
          if (cancelled) return off();
          unlisten = off;
          // Changes made between the snapshot and this subscription were not announced to us.
          collab.pull(v);
        });
      })
      .catch((e) => setError(String(e)));
    // The status bar follows the active panel of this window.
    const active = props.api.onDidActiveChange((e) => {
      if (!e.isActive) clearEditorStatus(me);
      else if (view) report(view);
    });
    return () => { cancelled = true; active.dispose(); unlisten?.(); unregister?.(); unregisterView?.(); view?.destroy(); viewRef.current = null; clearEditorStatus(me); };
  }, [doc, path, windowLabel, workspace.id, props.api, epoch]);

  // Right-click: editing, the language server actions at the clicked symbol (unless it is inside the selection),
  // the file's path; on an error card, its diagnostic.
  const onContextMenu = (e: React.MouseEvent) => {
    const v = viewRef.current;
    if (!v) return;
    const card = cardDiagnostic(e.target as Element);
    v.dispatch({ effects: closeHoverTooltips }); // the hover card would cover the menu (CodeMirror tooltips are above it)
    if (card) {
      const copy = (text: string) => () => void copyText(text, fail);
      return menu.open(e, [
        { type: "item", key: "msg", label: "Copier le message", onSelect: copy(card.item.diagnostic.message) },
        { type: "item", key: "loc", label: "Copier avec l’emplacement", onSelect: copy(diagnosticText(card.item, card.root)) },
      ]);
    }
    const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
    const sel = v.state.selection.main;
    if (pos != null && (pos < sel.from || pos > sel.to)) v.dispatch({ selection: { anchor: pos } });
    const item = (id: LspCommandId, text: string): MenuEntry => ({ type: "item", key: id, label: text, shortcut: shortcut(id), onSelect: () => { v.focus(); lspCommands[id](v); } });
    const selected = v.state.selection.ranges.filter((r) => !r.empty).map((r) => v.state.sliceDoc(r.from, r.to)).join(v.state.lineBreak);
    const copy = (text: string) => void copyText(text, fail);
    const replace = (text: string, userEvent: string) => { v.focus(); v.dispatch({ ...v.state.replaceSelection(text), userEvent, scrollIntoView: true }); };
    const line = v.state.doc.lineAt(v.state.selection.main.head).number;
    const rel = relativePath(filePath, workspace.root);
    menu.open(e, [
      { type: "item", key: "cut", label: "Couper", shortcut: shortcut("cut"), disabled: !selected, onSelect: () => void copyText(selected, fail).then((ok) => ok && replace("", "delete.cut")) },
      { type: "item", key: "copy", label: "Copier", shortcut: shortcut("copy"), disabled: !selected, onSelect: () => copy(selected) },
      { type: "item", key: "paste", label: "Coller", shortcut: shortcut("paste"), onSelect: () => void pasteText((t) => replace(t, "input.paste"), fail) },
      { type: "item", key: "all", label: "Tout sélectionner", shortcut: shortcut("selectAll"), onSelect: () => { v.focus(); selectAll(v); } },
      { type: "item", key: "comment", label: "Commenter la ligne", shortcut: shortcut("toggleComment"), onSelect: () => { v.focus(); toggleComment(v); } },
      { type: "item", key: "bp", label: fileBreakpoints().some((b) => b.line === line) ? "Supprimer le point d’arrêt" : "Ajouter un point d’arrêt", shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
      ...(servers.length ? [
        { type: "separator", key: "s-lsp" } as const,
        item("quickFix", "Afficher les corrections"), item("rename", "Renommer…"),
        item("definition", "Aller à la définition"), item("references", "Rechercher les références"), item("format", "Formater le document"),
      ] : []),
      ...(isSlint(path) ? [
        { type: "separator", key: "s-slint" } as const,
        { type: "item", key: "slint", label: "Aperçu Slint", shortcut: shortcut("preview"), disabled: !servers.length, onSelect: () => void showSlintPreview(v) } as const,
        { type: "item", key: "check", label: "Valider (cargo check)", onSelect: () => { showPanel("cargo"); buildWithCargo(windowLabel, fail, "check"); } } as const,
      ] : []),
      { type: "separator", key: "s-path" },
      { type: "item", key: "path", label: "Copier le chemin", onSelect: () => copy(filePath) },
      { type: "item", key: "rel", label: "Copier le chemin relatif", onSelect: () => copy(rel) },
      { type: "item", key: "line", label: "Copier chemin:ligne", onSelect: () => copy(`${rel}:${line}`) },
      { type: "separator", key: "s-reveal" },
      { type: "item", key: "tree", label: "Afficher dans l’explorateur de l’IDE", onSelect: () => revealFile(filePath) },
      { type: "item", key: "os", label: revealLabel, onSelect: () => void core.revealPath(workspace.id, filePath).catch(fail) },
    ]);
  };

  const resolve = (keepMine: boolean) => invoke("resolve_conflict", { workspace: workspace.id, doc, keepMine }).then(() => setError(null), (e) => setError(String(e)));

  return (
    <div className="flex h-full flex-col bg-surface">
      {status.conflict && (
        <InlineBanner
          variant="warning"
          className="m-2"
          message="Le fichier a été modifié sur le disque alors qu’il a des modifications non enregistrées."
          action={
            <span className="flex gap-2">
              <Button size="sm" variant="secondary" onClick={() => void resolve(true)}>Garder ma version</Button>
              <Button size="sm" variant="secondary" onClick={() => void resolve(false)}>Recharger depuis le disque</Button>
            </span>
          }
        />
      )}
      {error && <div className="px-4 py-1 text-xs text-danger">{error}</div>}
      {lspError && (
        <InlineBanner
          variant={lspError.variant}
          className="m-2"
          message={<span>{lspError.title}{lspError.detail && <span className="text-text-muted"> · {lspError.detail}</span>}</span>}
          action={<Button size="sm" variant="secondary" onClick={() => { setLspError(null); viewRef.current?.focus(); }}>Fermer</Button>}
        />
      )}
      {servers.map((s) => <InstallPrompt key={s} server={s} />)}
      <PathCrumbs root={workspace.root} path={path} />
      <div ref={host} className="selectable min-h-0 flex-1" onContextMenu={onContextMenu} />
      {menu.element}
    </div>
  );
}

/** Feeds the shared document status store from core events of this window. */
export function bindDocStatus(windowLabel: string): () => void {
  const off = onCore(windowLabel, (e) => {
    if (e.type === "docStatus") setDocStatus(e.doc, { dirty: e.dirty, conflict: e.conflict });
  });
  return () => void off.then((f) => f());
}
