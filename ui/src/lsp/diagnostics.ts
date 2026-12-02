import type { Extension, Text } from "@codemirror/state";
import { ViewPlugin } from "@codemirror/view";
import { setDiagnostics, type Diagnostic } from "@codemirror/lint";

interface Position { line: number; character: number }
/** An LSP `Diagnostic` (positions in UTF-16 code units, like CodeMirror's). */
export interface LspDiagnostic {
  range: { start: Position; end: Position };
  severity?: number;
  message: string;
  code?: string | number;
  source?: string;
}
/** Latest diagnostics of one file, by server key (`id@root`). */
export type FileDiagnostics = ReadonlyMap<string, LspDiagnostic[]>;
/** Subscribes to one file's diagnostics (called at once with the current ones); returns the unsubscribe. */
export type DiagnosticsFeed = (uri: string, listener: (byServer: FileDiagnostics) => void) => () => void;

/** Offset of an LSP position, clamped into `doc`: diagnostics may describe an older text. */
export function offsetOf(doc: Text, pos: Position): number {
  if (pos.line >= doc.lines) return doc.length;
  const line = doc.line(Math.max(0, pos.line) + 1);
  return line.from + Math.min(Math.max(0, pos.character), line.length);
}

const SEVERITY = ["error", "error", "warning", "info", "hint"] as const;

/** `code` spans of a server text (servers quote identifiers in backticks), as in the jet-01 tooltip. */
export function codeSpans(text: string): HTMLElement {
  const el = document.createElement("span");
  text.split("`").forEach((part, i) => {
    if (i % 2) el.appendChild(document.createElement("code")).textContent = part;
    else el.append(part);
  });
  return el;
}

/** The server diagnostic behind each editor diagnostic: code actions send it back to its server. */
const origins = new WeakMap<Diagnostic, { server: string; diagnostic: LspDiagnostic }>();
export const originOf = (d: Diagnostic) => origins.get(d);

function toDiagnostics(doc: Text, byServer: FileDiagnostics): Diagnostic[] {
  const out: Diagnostic[] = [];
  for (const [server, list] of byServer) {
    const name = server.slice(0, server.indexOf("@"));
    for (const d of list) {
      const from = offsetOf(doc, d.range.start);
      const origin = [d.source, d.code].filter((x) => x != null && x !== "").join(" ");
      const diagnostic: Diagnostic = {
        from, to: Math.max(from, offsetOf(doc, d.range.end)),
        severity: SEVERITY[d.severity ?? 1] ?? "error",
        message: d.message,
        renderMessage: () => codeSpans(d.message),
        // « rustc E0412 · rust-analyzer »; the server's name once when it is the source itself.
        source: d.source === name ? origin : [origin, name].filter(Boolean).join(" · "),
      };
      origins.set(diagnostic, { server, diagnostic: d });
      out.push(diagnostic);
    }
  }
  return out.sort((a, b) => a.from - b.from);
}

/** Shows the core's diagnostics for `uri` in this view (every view of the file, unlike the library's
 * `serverDiagnostics`, which only feeds one view per file). */
export function diagnosticsExtension(uri: string, feed: DiagnosticsFeed): Extension {
  return ViewPlugin.define((view) => {
    let alive = true;
    // Never dispatch while the view is being built or updated.
    const off = feed(uri, (byServer) => queueMicrotask(() => {
      if (alive) view.dispatch(setDiagnostics(view.state, toDiagnostics(view.state.doc, byServer)));
    }));
    return { destroy: () => { alive = false; off(); } };
  });
}
