import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorState } from "@codemirror/state";
import { EditorView, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
import { bracketMatching, indentOnInput } from "@codemirror/language";
import { Button, InlineBanner } from "@coresys/cscl-ui";
import { onCore } from "../lib/core";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { cmTheme } from "./cmTheme";
import { coreCollab } from "./collab";
import { docStatus, setDocStatus, subscribeDocStatus } from "./docStatus";
import { languageFor } from "./languages";
import { latencyProbe, summarize } from "./latency";

interface Snapshot { id: number; text: string; version: number; dirty: boolean; conflict: boolean }

export function EditorPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const { workspace, windowLabel } = useWorkbench();
  const kind = props.params.info.kind;
  const doc = kind.type === "editor" ? kind.doc : -1;
  const path = kind.type === "editor" ? kind.path : "";
  const host = useRef<HTMLDivElement>(null);
  const samples = useRef<number[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<string | null>(null);
  const status = useSyncExternalStore(subscribeDocStatus, () => docStatus(doc));

  useEffect(() => {
    let view: EditorView | undefined;
    let cancelled = false;
    const save = () => {
      invoke("save_document", { workspace: workspace.id, doc }).catch((e) => setError(String(e)));
      return true;
    };
    invoke<Snapshot>("open_document", { workspace: workspace.id, doc })
      .then((snap) => {
        if (cancelled || !host.current) return;
        setDocStatus(doc, { dirty: snap.dirty, conflict: snap.conflict });
        const sync = coreCollab(workspace.id, doc, snap.version);
        view = new EditorView({
          parent: host.current,
          state: EditorState.create({
            doc: snap.text,
            extensions: [
              lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
              indentOnInput(), bracketMatching(), search({ top: true }), highlightSelectionMatches(),
              keymap.of([{ key: "Mod-s", run: save, preventDefault: true }, indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap]),
              ...languageFor(path), cmTheme, sync.extension, latencyProbe(samples.current),
            ],
          }),
        });
        const v = view;
        void onCore(windowLabel, (e) => {
          if (e.type === "docChanged" && e.doc === doc) sync.pull(v);
        }).then((off) => (cancelled ? off() : (unlisten = off)));
      })
      .catch((e) => setError(String(e)));
    let unlisten: (() => void) | undefined;
    return () => { cancelled = true; unlisten?.(); view?.destroy(); };
  }, [doc, path, windowLabel, workspace.id]);

  // Tab title shows unsaved state.
  useEffect(() => {
    props.api.setTitle(status.dirty ? `${props.params.info.title} ●` : props.params.info.title);
  }, [status.dirty, props.api, props.params.info.title]);

  const resolve = (keepMine: boolean) => invoke("resolve_conflict", { workspace: workspace.id, doc, keepMine }).catch((e) => setError(String(e)));

  const reportLatency = () => {
    const s = summarize(samples.current);
    setReport(`n=${s.n} p50=${s.p50.toFixed(1)} ms p95=${s.p95.toFixed(1)} ms`);
  };

  return (
    <div className="flex h-full flex-col">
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
      {error && <div className="px-2 py-1 text-xs text-danger">{error}</div>}
      <div className="flex items-center gap-2 border-b border-border px-2 py-1 text-xs text-text-muted">
        <span className="min-w-0 flex-1 truncate" title={path}>{path}</span>
        {report && <span>{report}</span>}
        <Button size="sm" variant="ghost" onClick={reportLatency}>Latence p95</Button>
      </div>
      <div ref={host} className="selectable min-h-0 flex-1" />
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
