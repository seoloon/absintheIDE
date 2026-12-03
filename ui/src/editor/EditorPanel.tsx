import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorState } from "@codemirror/state";
import { EditorView, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import { ChevronRight } from "lucide-react";
import { Button, InlineBanner, useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { onCore } from "../lib/core";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { cmTheme } from "./cmTheme";
import { coreCollab } from "./collab";
import { registerEditor } from "./commands";
import { docStatus, setDocStatus, subscribeDocStatus } from "./docStatus";
import { clearEditorStatus, setEditorStatus } from "./editorStatus";
import { languageFor, languageName } from "./languages";
import { latencyProbe, summarize } from "./latency";
import { diagnosticsExtension } from "../lsp/diagnostics";
import { diagnosticsFeed, lspClient } from "../lsp/clients";
import { lspCommands, lspExtensions, type LspCommandId } from "../lsp/extensions";
import type { LspReport } from "../lsp/clients";
import { registerView } from "../lsp/workspace";
import { InstallPrompt } from "../lsp/InstallPrompt";
import { useShortcutLabel } from "../workbench/shortcuts";

/** `lsp`: the language server channel of this file, if any; `uri`: how servers name it. */
interface Snapshot { id: number; text: string; version: number; dirty: boolean; conflict: boolean; lineEnding: string; lsp: string | null; uri: string }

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
  const { workspace, windowLabel, openFile } = useWorkbench();
  const kind = props.params.info.kind;
  const doc = kind.type === "editor" ? kind.doc : -1;
  const path = kind.type === "editor" ? kind.path : "";
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const openRef = useRef(openFile);
  openRef.current = openFile;
  const menu = useContextMenu();
  const dialogs = useDialogs();
  const dialogsRef = useRef(dialogs);
  dialogsRef.current = dialogs;
  const shortcut = useShortcutLabel();
  const [error, setError] = useState<string | null>(null);
  const [lspError, setLspError] = useState<LspReport | null>(null);
  const [server, setServer] = useState<string | null>(null);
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
        void sync.flush(view)
          .then(() => invoke("save_document", { workspace: workspace.id, doc }))
          .then(() => setError(null), (e) => setError(String(e)));
      }
      return true;
    };
    invoke<Snapshot>("open_document", { workspace: workspace.id, doc })
      .then((snap) => {
        if (cancelled || !host.current) return;
        lineEnding = snap.lineEnding;
        setServer(snap.lsp);
        setDocStatus(doc, { dirty: snap.dirty, conflict: snap.conflict });
        sync = coreCollab(workspace.id, doc, snap.version, () => { if (!cancelled) setEpoch((n) => n + 1); });
        const collab = sync;
        view = new EditorView({
          parent: host.current,
          state: EditorState.create({
            doc: snap.text,
            extensions: [
              lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
              indentOnInput(), bracketMatching(), search({ top: true }), highlightSelectionMatches(),
              keymap.of([{ key: "Mod-s", run: save, preventDefault: true }, indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap]),
              ...languageFor(path), cmTheme, collab.extension, latencyProbe(samples),
              diagnosticsExtension(snap.uri, diagnosticsFeed(windowLabel)),
              snap.lsp ? lspExtensions(lspClient(windowLabel, snap.lsp, (p) => openRef.current(p)), snap.uri, snap.lsp, dialogsRef.current, setLspError) : [],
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

  // Right-click: the language server actions, at the clicked symbol (unless it is inside the selection).
  const onContextMenu = (e: React.MouseEvent) => {
    const v = viewRef.current;
    if (!v) return;
    const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
    const sel = v.state.selection.main;
    if (pos != null && (pos < sel.from || pos > sel.to)) v.dispatch({ selection: { anchor: pos } });
    const item = (id: LspCommandId, label: string) => ({ type: "item" as const, key: id, label: `${label} (${shortcut(id)})`, onSelect: () => { v.focus(); lspCommands[id](v); } });
    menu.open(e, [
      item("quickFix", "Afficher les corrections"), item("rename", "Renommer…"),
      item("definition", "Aller à la définition"), item("references", "Rechercher les références"), item("format", "Formater le document"),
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
      {server && <InstallPrompt server={server} />}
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
