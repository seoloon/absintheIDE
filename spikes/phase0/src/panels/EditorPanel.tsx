import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { search, searchKeymap, highlightSelectionMatches } from "@codemirror/search";
import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { Button } from "@coresys/cscl-ui";
import { cmTheme } from "./cmTheme";
import { latencyProbe, summarize } from "./latency";
import type { PanelInfo } from "../dock/types";

const languageFor = (path: string) =>
  path.endsWith(".rs") ? [rust()] : /\.[cm]?[jt]sx?$/.test(path) ? [javascript({ jsx: true, typescript: /tsx?$/.test(path) })] : [];

export function EditorPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const host = useRef<HTMLDivElement>(null);
  const samples = useRef<number[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<string | null>(null);
  const kind = props.params.info.kind;
  const path = kind.type === "editor" ? kind.path : "";

  useEffect(() => {
    let view: EditorView | undefined;
    let cancelled = false;
    invoke<string>("read_file", { path })
      .then((text) => {
        if (cancelled || !host.current) return;
        view = new EditorView({
          parent: host.current,
          state: EditorState.create({
            doc: text,
            extensions: [
              lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
              search({ top: true }), highlightSelectionMatches(),
              keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
              ...languageFor(path), cmTheme, latencyProbe(samples.current),
            ],
          }),
        });
      })
      .catch((e) => setError(String(e)));
    return () => { cancelled = true; view?.destroy(); };
  }, [path]);

  const reportLatency = () => {
    const s = summarize(samples.current);
    setReport(`n=${s.n} p50=${s.p50.toFixed(1)} ms p95=${s.p95.toFixed(1)} ms`);
    void invoke("report_metric", { name: "keystroke_p95_ms", value: s.p95 });
    void invoke("report_metric", { name: "keystroke_p50_ms", value: s.p50 });
  };

  if (error) return <div className="p-4 text-sm text-danger">{error}</div>;
  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-border px-2 py-1 text-xs text-text-muted">
        <span className="min-w-0 flex-1 truncate">{path}</span>
        {report && <span>{report}</span>}
        <Button size="sm" variant="ghost" onClick={reportLatency}>Latence p95</Button>
      </div>
      <div ref={host} className="min-h-0 flex-1 selectable" />
    </div>
  );
}
