import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorState } from "@codemirror/state";
import { autocompletion } from "@codemirror/autocomplete";
import { snippetSource } from "../plugins/store";
import { languageId, pluginMenu } from "../plugins/run";
import { EditorView, closeHoverTooltips, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, selectAll, toggleComment } from "@codemirror/commands";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import { Bug, ChevronRight, CircleDot, CircleDotDashed, CircleMinus, ClipboardPaste, Copy, Eye, FolderOpen, GitCompareArrows, History, ListTree, MessageSquareCode, PenLine, Play, Scissors, Sparkles, TextSelect, Undo2, Wrench } from "lucide-react";
import { Button, InlineBanner, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore, revealLabel } from "../lib/core";
import { relativePath, withRootSeparator } from "../lib/paths";
import { copyText, editorClipboard, useFail } from "../lib/clipboard";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { cmTheme } from "./cmTheme";
import { coreCollab } from "./collab";
import { editorCommands, registerEditor } from "./commands";
import { commandEntry } from "../commands/builtin";
import type { Ctx } from "../commands/registry";
import { quickActions } from "../lsp/codeActions";
import { blockedLabel, projectView, restricted } from "../project/projectStore";
import { docStatus, setDocStatus, subscribeDocStatus } from "./docStatus";
import { clearEditorStatus, setEditorStatus } from "./editorStatus";
import { isSlint, languageFor, languageName } from "./languages";
import { latencyProbe, summarize } from "./latency";
import { cardDiagnostic, diagnosticsExtension, originOf, type LspDiagnostic } from "../lsp/diagnostics";
import { forEachDiagnostic } from "@codemirror/lint";
import { diagnosticText } from "../lsp/diagnosticText";
import { diagnosticsFeed, lspClient } from "../lsp/clients";
import { completion, formatBeforeSave, lspCommands, lspExtensions, showSlintPreview, type LspCommandId } from "../lsp/extensions";
import { formatsOnSave } from "../lib/settings";
import type { LspReport } from "../lsp/clients";
import { registerView } from "../lsp/workspace";
import { runnableCommand, runnables, runnableVerb, type Runnable } from "../lsp/runnables";
import { InstallPrompt } from "../lsp/InstallPrompt";
import { buildWithCargo } from "../lsp/CargoPanel";
import { useShortcutLabel } from "../workbench/shortcuts";
import { editorShortcuts } from "../workbench/editorKeys";
import { breakpointsGutter } from "../debug/Breakpoints";
import { acceptedMarks, ACCEPTED_EVENT, type AcceptedRegion } from "../agents/AcceptedMarks";
import { selectSession } from "../agents/agentsStore";
import { applyLocally } from "../lsp/applyEdit";
import { useDebugActions } from "../debug/DebugToolbar";
import { debugView, samePath } from "../debug/session";
import type { Breakpoint } from "../lib/core";
import { setHistoryPath, useGit } from "../git/gitStore";
import { repoPath, useOpenDiff } from "../git/compare";
import { confirmMarkers, useRunOp } from "../git/confirmLoss";
import { GUTTER_MAX, gitBlockAt, gitGutter, setGitBase } from "../git/gutter";
import { conflictField, conflictMarks } from "../git/conflicts";
import { discardHunk, stageHunk, toText } from "../git/hunks";
import { tr, trn } from "../lib/i18n.ts";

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
    <nav aria-label={tr("editorPanel.file_location")} className="flex h-8 min-w-0 shrink-0 items-center gap-1 overflow-hidden px-4 text-xs text-text-muted">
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
    // Restricted mode: listed, not runnable.
    const blocked = restricted();
    const runs = list.map((r, i): MenuEntry => ({
      type: "item", icon: Play, key: String(i), label: blockedLabel(label(verbs[i], i), blocked), disabled: blocked,
      onSelect: () => {
        const { args, cwd } = runnableCommand(r);
        void core.cargoTerminal(windowLabel, args, cwd).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
      },
    }));
    const debugs = list.map((r, i): MenuEntry => ({
      type: "item", icon: Bug, key: `d${i}`, label: blockedLabel(label(tr("editorPanel.debug"), i), blocked), disabled: blocked,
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
      title: bp ? tr("editorPanel.breakpoint_condition") : tr("editorPanel.conditional_breakpoint"),
      body: tr("editorPanel.line_the_program_stops_when", { line }),
      label: "Expression", initialValue: bp?.condition ?? "", confirmLabel: tr("editorPanel.apply"),
    });
    if (condition) setBreakpoints([...fileBreakpoints().filter((b) => b.line !== line), { line, condition }]);
  };
  const breakpointMenu = (e: MouseEvent, line: number, bp: Breakpoint | undefined) => menu.open(e, bp ? [
    { type: "item", icon: CircleDot, key: "remove", label: tr("editorPanel.remove_breakpoint"), shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
    { type: "item", icon: PenLine, key: "cond", label: tr("editorPanel.edit_condition"), onSelect: () => void editCondition(line, bp) },
    ...(bp.condition ? [{ type: "item", icon: CircleMinus, key: "uncond", label: tr("editorPanel.remove_condition"), onSelect: () => setBreakpoints(fileBreakpoints().map((b) => (b.line === line ? { line } : b))) } as MenuEntry] : []),
  ] : [
    { type: "item", icon: CircleDot, key: "add", label: tr("editorPanel.add_breakpoint"), shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
    { type: "item", icon: CircleDotDashed, key: "addcond", label: tr("editorPanel.add_conditional_breakpoint"), onSelect: () => void editCondition(line, undefined) },
  ]);
  // The margin mark of an accepted region (agents): undo that acceptance, or open the session.
  const acceptedMenu = (e: MouseEvent, r: AcceptedRegion) => menu.open(e, [
    { type: "item", icon: Undo2, key: "undo", label: tr("editorPanel.undo_accept"), onSelect: () => void core.proposalsUndo(r.session, windowLabel, r.id).then(async (o) => {
      for (const l of o.local) await applyLocally(l).catch(() => false);
      window.dispatchEvent(new Event(ACCEPTED_EVENT));
    }, (err) => void failRef.current(String((err as { message?: string })?.message ?? err))) },
    { type: "item", icon: Sparkles, key: "session", label: tr("editorPanel.open_session"), onSelect: () => { selectSession(r.session); showPanel("agentConversation"); } },
  ]);
  const acceptedMenuRef = useRef(acceptedMenu);
  acceptedMenuRef.current = acceptedMenu;
  const breakpointRef = useRef({ toggle: toggleBreakpoint, menu: breakpointMenu });
  breakpointRef.current = { toggle: toggleBreakpoint, menu: breakpointMenu };
  const runMenuRef = useRef(runMenu);
  runMenuRef.current = runMenu;
  const [error, setError] = useState<string | null>(null);
  const [lspError, setLspError] = useState<LspReport | null>(null);
  const [servers, setServers] = useState<string[]>([]);
  // Bumped when the core no longer has the updates this view misses: the view is rebuilt from the snapshot.
  const [epoch, setEpoch] = useState(0);
  // Git (conception §2.6, §3): the file from the repository root, the index's text, the conflicts left in it.
  const git = useGit().info;
  const rel = repoPath(path, git?.root);
  const entry = rel ? git?.status?.entries.find((e) => e.path === rel) : undefined;
  const [viewReady, setViewReady] = useState(0);
  const [conflicts, setConflicts] = useState(0);
  const [block, setBlock] = useState<{ pos: number; x: number; y: number } | null>(null);
  const indexRaw = useRef<string | null>(null);
  const baseKey = useRef("");
  const saveRef = useRef<(() => Promise<boolean>) | null>(null);
  const openDiff = useOpenDiff();
  const runOp = useRunOp();
  const blockRef = useRef((_v: EditorView, _pos: number, _e: MouseEvent) => {});
  // Alt+Entrée's quick actions: where the cursor is, and the Git block's actions at the cursor (read when used).
  const quickCtxRef = useRef((_v: EditorView): Ctx => ({ windowLabel }));
  const hunkRef = useRef((_op: "discard" | "stage" | "diff") => {});
  blockRef.current = (_v, pos, e) => setBlock({ pos, x: e.clientX, y: e.clientY });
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
        indent: unit === "\t" ? tr("editorPanel.tabs") : tr("editorPanel.spaces", { length: unit.length }),
        lineEnding, language: languageName(path),
        latency: samples.length ? summarize(samples) : undefined,
      }, me);
    };
    const pluginEvent = (event: string) => void invoke("plugin_event", { window: windowLabel, event, file: filePath, language: languageId(path) }).catch(() => {});
    // Local edits not yet pushed would otherwise be missing from the file (and wrongly marked saved).
    // Whether the last save reached the disk (« Marquer comme résolu » stops when it did not).
    let saving: Promise<boolean> = Promise.resolve(true);
    const save = () => {
      if (view && sync) {
        const [v, s] = [view, sync];
        saving = (formatsOnSave(path) ? formatBeforeSave(v) : Promise.resolve())
          .then(() => s.flush(v))
          .then(() => invoke("save_document", { workspace: workspace.id, doc }))
          .then(() => { setError(null); pluginEvent("document-saved"); return true; }, (e) => { setError(String(e)); return false; });
      }
      return true;
    };
    saveRef.current = () => { save(); return saving; };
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
              acceptedMarks(windowLabel, path, (e, r) => acceptedMenuRef.current(e, r)),
              breakpointsGutter(path, (line) => breakpointRef.current.toggle(line), (e, line, bp) => breakpointRef.current.menu(e, line, bp)),
              lineNumbers(), gitGutter((v, pos, e) => blockRef.current(v, pos, e)), conflictMarks,
              highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
              indentOnInput(), bracketMatching(), search({ top: true }), highlightSelectionMatches(),
              keymap.of([indentWithTab, ...editorKeymap, ...historyKeymap, ...searchKeymap]),
              // The IDE's editing shortcuts, from the bindings in use (before CodeMirror's Mod-f, Mod-a…).
              editorShortcuts({
                save, find: (ev) => openSearchPanel(ev), selectAll, toggleComment,
                ...editorClipboard((e) => failRef.current(e)),
              }),
              quickActions((qv) => quickCtxRef.current(qv)),
              ...languageFor(path), cmTheme, collab.extension, latencyProbe(samples),
              diagnosticsExtension(snap.uri, diagnosticsFeed(windowLabel), path, workspace.root, (e) => failRef.current(e)),
              snap.lsp ? lspExtensions(lspClient(windowLabel, snap.lsp, (p) => openRef.current(p)), snap.uri, snap.servers, dialogsRef.current, setLspError, snippetSource(languageId(path)))
                : autocompletion({ override: [completion, snippetSource(languageId(path))], activateOnTypingDelay: 0 }),
              snap.servers.some((s) => s.startsWith("rust-analyzer@")) ? runnables((e, list) => runMenuRef.current(e, list)) : [],
              EditorView.updateListener.of((u) => {
                if (u.selectionSet || u.docChanged || u.focusChanged) report(u.view);
                if (u.docChanged) setConflicts(u.state.field(conflictField).conflicts.length);
              }),
            ],
          }),
        });
        const v = view;
        viewRef.current = v;
        report(v);
        pluginEvent("document-opened");
        setConflicts(v.state.field(conflictField).conflicts.length);
        baseKey.current = "";
        setViewReady((n) => n + 1);
        unregisterView = registerView(snap.uri, v);
        unregister = registerEditor(props.api.id, {
          save, find: () => { v.focus(); openSearchPanel(v); },
          lsp: (id) => { v.focus(); lspCommands[id](v); },
          // The shortcut says why nothing opens (the button and menus are disabled then).
          slintPreview: () => {
            if (!isSlint(path)) return;
            if (snap.servers.length) void showSlintPreview(v);
            else failRef.current(tr("editorPanel.slint_preview_unavailable_no_slint"));
          },
          servers: snap.servers,
          view: v,
          hunk: (op) => hunkRef.current(op),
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

  // The margin's marks compare with the index: read again when the status says this file (or HEAD) changed.
  useEffect(() => {
    const v = viewRef.current;
    if (!v) return;
    // A changed file is read with each status (a block staged elsewhere keeps it « modified »); a clean one when HEAD moves.
    const key = !rel || !git?.status ? "none" : entry ? null : `clean:${git.status.oid}`;
    if (key !== null && key === baseKey.current) return;
    baseKey.current = key ?? "";
    // No marks for a huge file (gutter.ts): its index is not read either.
    if (!rel || !git?.status || v.state.doc.length > GUTTER_MAX) {
      indexRaw.current = null;
      return void v.dispatch({ effects: setGitBase.of(null) });
    }
    let cancelled = false;
    core.gitFileAt(windowLabel, "INDEX", rel).then((t) => {
      if (cancelled || viewRef.current !== v) return;
      const known = t.exists && !t.binary && t.text !== null;
      indexRaw.current = known ? t.text : null;
      v.dispatch({ effects: setGitBase.of(known ? toText(t.text!) : null) });
    }, () => {});
    return () => { cancelled = true; };
  }, [git?.status, rel, entry, viewReady, windowLabel]);

  // A margin mark's block: « Rejeter », « Indexer », « Ouvrir le diff ».
  const blockAt = block && viewRef.current ? gitBlockAt(viewRef.current.state, block.pos) : null;
  useEffect(() => {
    if (!block) return;
    const close = (e: Event) => { if (!(e.target as Element).closest?.(".git-block")) setBlock(null); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setBlock(null);
    window.addEventListener("mousedown", close, true);
    window.addEventListener("keydown", esc, true);
    return () => { window.removeEventListener("mousedown", close, true); window.removeEventListener("keydown", esc, true); };
  }, [block]);
  const discardBlock = (at = blockAt) => {
    const v = viewRef.current;
    if (!v || !at) return;
    v.dispatch({ changes: discardHunk(at.original.toString(), v.state.doc, at.chunk), userEvent: "revert", scrollIntoView: true });
    setBlock(null);
    v.focus();
  };
  const stageBlock = async (at = blockAt) => {
    const v = viewRef.current;
    if (!v || !at || !rel || indexRaw.current === null) return;
    const index = indexRaw.current;
    const content = stageHunk(index, v.state.doc.toString(), at.chunk);
    setBlock(null);
    // Staged meanwhile elsewhere (a terminal): that would be overwritten; the marks are read again instead.
    const now = await core.gitFileAt(windowLabel, "INDEX", rel).catch(() => null);
    if (!now || now.text !== index) {
      baseKey.current = "";
      setViewReady((n) => n + 1);
      return void fail(tr("editorPanel.this_file_s_index_changed"));
    }
    void runOp({ kind: "stageContent", path: rel, content: Array.from(new TextEncoder().encode(content)) });
  };
  const diffWithIndex = () => {
    setBlock(null);
    if (rel) openDiff({ kind: "rev", rev: "INDEX", path: rel }, { kind: "worktree", path: filePath });
  };
  hunkRef.current = (op) => {
    const v = viewRef.current;
    const at = v && gitBlockAt(v.state, v.state.selection.main.head);
    if (op === "discard") discardBlock(at);
    else if (op === "stage") void stageBlock(at);
    else diffWithIndex();
  };
  quickCtxRef.current = (v) => {
    const sel = v.state.selection.main;
    // The diagnostics under the cursor (the quick action « Demander à l'agent de corriger »).
    const diagnostics: LspDiagnostic[] = [];
    forEachDiagnostic(v.state, (d, f, t) => {
      const o = originOf(d);
      if (o && f <= sel.to && t >= sel.from) diagnostics.push(o.diagnostic);
    });
    return {
      diagnostics: diagnostics.length ? diagnostics : undefined,
      windowLabel, workspace, file: filePath, language: languageName(path), profile: projectView().profile ?? undefined,
      selection: sel.empty ? undefined : { from: sel.from, to: sel.to, text: v.state.sliceDoc(sel.from, sel.to) },
      gitHunk: gitBlockAt(v.state, sel.head)?.chunk, editor: editorCommands(props.api.id),
    };
  };

  // A conflicted file (the status says so): its banner. « Marquer comme résolu » saves it first (git reads the disk).
  const conflicted = !!entry?.conflict;
  const markResolved = async () => {
    if (!rel) return;
    if (!(await confirmMarkers(dialogs, conflicts))) return;
    // git adds the file on disk: not when it could not be saved.
    if (status.dirty && !(await saveRef.current?.())) return;
    void runOp({ kind: "markResolved", paths: [rel] });
  };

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
        { type: "item", icon: Copy, key: "msg", label: tr("editorPanel.copy_message"), onSelect: copy(card.item.diagnostic.message) },
        { type: "item", icon: Copy, key: "loc", label: tr("editorPanel.copy_with_location"), onSelect: copy(diagnosticText(card.item, card.root)) },
      ]);
    }
    const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
    const sel = v.state.selection.main;
    if (pos != null && (pos < sel.from || pos > sel.to)) v.dispatch({ selection: { anchor: pos } });
    // Title and keys from the command registry; on this editor.
    const item = (id: LspCommandId): MenuEntry => commandEntry(`lsp.${id}`, shortcut, { onSelect: () => { v.focus(); lspCommands[id](v); } });
    const clip = editorClipboard(fail);
    const selected = clip.selected(v);
    const copy = (text: string) => void copyText(text, fail);
    const line = v.state.doc.lineAt(v.state.selection.main.head).number;
    const rel = relativePath(filePath, workspace.root);
    // From the repository root (the project may be a folder of it).
    const inRepo = repoPath(filePath, git?.root);
    menu.open(e, [
      { type: "item", icon: Scissors, key: "cut", label: tr("editorPanel.cut"), shortcut: shortcut("cut"), disabled: !selected, onSelect: () => clip.cut(v) },
      { type: "item", icon: Copy, key: "copy", label: tr("editorPanel.copy"), shortcut: shortcut("copy"), disabled: !selected, onSelect: () => clip.copy(v) },
      { type: "item", icon: ClipboardPaste, key: "paste", label: tr("editorPanel.paste"), shortcut: shortcut("paste"), onSelect: () => clip.paste(v) },
      { type: "item", icon: TextSelect, key: "all", label: tr("editorPanel.select_all"), shortcut: shortcut("selectAll"), onSelect: () => { v.focus(); selectAll(v); } },
      { type: "item", icon: MessageSquareCode, key: "comment", label: tr("editorPanel.comment_line"), shortcut: shortcut("toggleComment"), onSelect: () => { v.focus(); toggleComment(v); } },
      { type: "item", icon: CircleDot, key: "bp", label: fileBreakpoints().some((b) => b.line === line) ? tr("editorPanel.remove_breakpoint") : tr("editorPanel.add_breakpoint"), shortcut: shortcut("toggleBreakpoint"), onSelect: () => toggleBreakpoint(line) },
      { type: "separator", key: "s-lsp" },
      // Alt+Entrée: the quick actions also without a language server.
      item("quickFix"),
      ...(servers.length ? [item("rename"), item("definition"), item("references"), item("format")] : []),
      ...(isSlint(path) ? [
        { type: "separator", key: "s-slint" } as const,
        { type: "item", icon: Eye, key: "slint", label: tr("editorPanel.slint_preview"), shortcut: shortcut("preview"), disabled: !servers.length, onSelect: () => void showSlintPreview(v) } as const,
        { type: "item", icon: Wrench, key: "check", label: blockedLabel(tr("editorPanel.validate_cargo_check"), restricted()), disabled: restricted(), onSelect: () => { showPanel("cargo"); buildWithCargo(windowLabel, fail, "check"); } } as const,
      ] : []),
      { type: "separator", key: "s-git" },
      {
        type: "item", icon: GitCompareArrows, key: "cmpHead", label: tr("editorPanel.compare_with_head"), disabled: !inRepo || !git?.status,
        onSelect: () => inRepo && openDiff({ kind: "rev", rev: "HEAD", path: inRepo }, { kind: "worktree", path: filePath }),
      },
      {
        type: "item", icon: History, key: "history", label: tr("editorPanel.file_history"), disabled: !inRepo || !git?.status,
        onSelect: () => { if (inRepo) { setHistoryPath(inRepo); showPanel("history"); } },
      },
      { type: "separator", key: "s-path" },
      { type: "item", icon: Copy, key: "path", label: tr("editorPanel.copy_path"), onSelect: () => copy(filePath) },
      { type: "item", icon: Copy, key: "rel", label: tr("editorPanel.copy_relative_path"), onSelect: () => copy(rel) },
      { type: "item", icon: Copy, key: "line", label: tr("editorPanel.copy_path_line"), onSelect: () => copy(`${rel}:${line}`) },
      { type: "separator", key: "s-reveal" },
      { type: "item", icon: ListTree, key: "tree", label: tr("editorPanel.reveal_in_the_ide_explorer"), onSelect: () => revealFile(filePath) },
      { type: "item", icon: FolderOpen, key: "os", label: revealLabel, onSelect: () => void core.revealPath(workspace.id, filePath).catch(fail) },
      ...pluginMenu("editor", languageId(path), { window: windowLabel, file: filePath, selection: selected ? v.state.sliceDoc(v.state.selection.main.from, v.state.selection.main.to) : null }),
    ]);
  };

  const resolve = (keepMine: boolean) => invoke("resolve_conflict", { workspace: workspace.id, doc, keepMine }).then(() => setError(null), (e) => setError(String(e)));

  return (
    <div className="flex h-full flex-col bg-surface">
      {status.conflict && (
        <InlineBanner
          variant="warning"
          className="m-2"
          message={tr("editorPanel.the_file_changed_on_disk")}
          action={
            <span className="flex gap-2">
              <Button size="sm" variant="secondary" onClick={() => void resolve(true)}>{tr("editorPanel.keep_my_version")}</Button>
              <Button size="sm" variant="secondary" onClick={() => void resolve(false)}>{tr("editorPanel.reload_from_disk")}</Button>
            </span>
          }
        />
      )}
      {conflicted && rel && (
        <InlineBanner
          variant="warning"
          className="m-2"
          message={conflicts ? trn("editorPanel.conflicts_here", conflicts) : tr("editorPanel.git_conflict_no_marker_left")}
          action={
            <span className="flex flex-wrap gap-2">
              <Button size="sm" variant="secondary" onClick={() => openDiff({ kind: "rev", rev: ":2", path: rel }, { kind: "rev", rev: ":3", path: rel })}>{tr("editorPanel.compare_versions")}</Button>
              <Button size="sm" variant="secondary" onClick={() => void runOp({ kind: "takeSide", paths: [rel], side: "ours" })}>{tr("editorPanel.take_ours")}</Button>
              <Button size="sm" variant="secondary" onClick={() => void runOp({ kind: "takeSide", paths: [rel], side: "theirs" })}>{tr("editorPanel.take_theirs")}</Button>
              <Button size="sm" variant="secondary" onClick={() => void markResolved()}>{tr("editorPanel.mark_as_resolved")}</Button>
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
          action={<Button size="sm" variant="secondary" onClick={() => { setLspError(null); viewRef.current?.focus(); }}>{tr("editorPanel.close")}</Button>}
        />
      )}
      {servers.map((s) => <InstallPrompt key={s} server={s} />)}
      <PathCrumbs root={workspace.root} path={path} />
      <div ref={host} className="selectable min-h-0 flex-1" onContextMenu={onContextMenu} />
      {menu.element}
      {block && blockAt && (
        <div
          role="dialog"
          aria-label={tr("editorPanel.changed_hunk")}
          className="git-block fixed z-50 flex w-[min(560px,80vw)] flex-col overflow-hidden rounded-[10px] border border-border bg-surface-raised text-[12px] shadow-[var(--shadow-float)]"
          // Below the clicked mark, or above it near the bottom of the window.
          style={{ left: Math.max(8, Math.min(block.x + 8, window.innerWidth - 570)), ...(block.y + 260 < window.innerHeight ? { top: block.y + 8 } : { bottom: window.innerHeight - block.y + 8 }) }}
        >
          {blockAt.chunk.fromA === blockAt.chunk.toA ? (
            <p className="px-3 py-2 text-text-muted">{tr("editorPanel.added_lines_absent_from_the")}</p>
          ) : (
            <pre className="selectable max-h-48 overflow-auto px-3 py-2 font-mono text-[12px]" style={{ background: "color-mix(in srgb, var(--color-danger) 10%, transparent)" }}>
              {blockAt.original.sliceString(blockAt.chunk.fromA, Math.max(blockAt.chunk.fromA, blockAt.chunk.toA - 1))}
            </pre>
          )}
          <div className="flex items-center gap-1 border-t border-border px-2 py-1.5">
            <span className="px-1 text-text-muted">Index</span>
            <span className="flex-1" />
            <Button size="sm" variant="ghost" onClick={() => discardBlock()}>{tr("editorPanel.discard_hunk")}</Button>
            <Button size="sm" variant="secondary" disabled={indexRaw.current === null} onClick={() => void stageBlock()}>{tr("editorPanel.stage_hunk")}</Button>
            <Button size="sm" variant="secondary" onClick={diffWithIndex}>{tr("editorPanel.open_diff")}</Button>
          </div>
        </div>
      )}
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
