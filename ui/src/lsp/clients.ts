import { useCallback, useSyncExternalStore } from "react";
import { Facet } from "@codemirror/state";
import { LSPClient, LSPPlugin } from "@codemirror/lsp-client";
import { core, onCore } from "../lib/core";
import type { DiagnosticsFeed, FileDiagnostics, LspDiagnostic } from "./diagnostics";
import { coreTransport } from "./transport";
import { CoreWorkspace, uriToPath, viewFor } from "./workspace";
import { sanitizeHTML } from "./sanitize";
import { refreshInlayHints } from "./inlayHints";
import { tr } from "../lib/i18n.ts";

/** How an editor shows what its language server could not do (an app banner, not CodeMirror's bare dialog). */
export interface LspReport { variant: "error" | "warning" | "info"; title: string; detail?: string }
export const lspReport = Facet.define<(r: LspReport) => void, ((r: LspReport) => void) | null>({ combine: (v) => v[0] ?? null });

// The library's own commands (definition, formatting, signature) report in English.
const TITLES: Record<string, string> = {
  "Formatting request failed": tr("clients.formatting_failed"),
  "Find definition failed": tr("clients.definition_not_found"),
  "Signature request failed": tr("clients.signature_unavailable"),
  "Finding references failed": tr("clients.cannot_search_references"),
  "Rename request failed": tr("clients.cannot_rename"),
};

// shortcut: replaces the library's `reportError` (a CodeMirror dialog without our design) for every editor;
// to revisit if @codemirror/lsp-client gains an error hook.
LSPPlugin.prototype.reportError = function (this: LSPPlugin, message: string, err: unknown) {
  const detail = (err as { message?: string })?.message ?? String(err);
  const report = this.view.state.facet(lspReport);
  if (report) report({ variant: "error", title: TITLES[message] ?? message, detail });
  else console.error(message, err);
};

/** `window/showMessage`: shown in the first editor of the client (types 1–3: error, warning, info). */
function showMessage(client: LSPClient, params: { type: number; message: string }): boolean {
  const view = client.workspace.files.map((f) => f.getView()).find((v) => v);
  const report = view?.state.facet(lspReport);
  if (report && params.type <= 3) {
    const variant = params.type === 1 ? "error" : params.type === 2 ? "warning" : "info";
    report({ variant, title: variant === "error" ? tr("clients.language_server_error") : tr("clients.language_server_message"), detail: params.message });
  }
  return true;
}

interface Channel { client: LSPClient; open: (path: string) => void }
/** One LSP client per channel; this module lives as long as the window (one webview per window). */
const channels = new Map<string, Channel>();

/** This window's client of `server` (the core answers `initialize` and knows the root: no `rootUri`).
 * `open` shows a file in an editor of the window (jumps to another file); the latest one is used. */
export function lspClient(windowLabel: string, server: string, open: (path: string) => void): LSPClient {
  let ch = channels.get(server);
  if (!ch) {
    const channel: Channel = {
      open,
      client: new LSPClient({
        timeout: 10_000,
        sanitizeHTML,
        // Forwarded by the core, which answered the server's request.
        notificationHandlers: {
          "workspace/inlayHint/refresh": (client) => { refreshInlayHints(client); return true; },
          "window/showMessage": showMessage,
        },
        workspace: (client) => new CoreWorkspace(client, (uri) => {
          channel.open(uriToPath(uri));
          return viewFor(uri, 10_000).then((v) => { v?.focus(); return v; });
        }),
      }),
    };
    channel.client.connect(coreTransport(windowLabel, server));
    channels.set(server, ch = channel);
  }
  ch.open = open;
  return ch.client;
}

// Diagnostics: one store per window, fed by every server (`diagnostics` events), read by every view.
const store = new Map<string, Map<string, LspDiagnostic[]>>();
const listeners = new Map<string, Set<(d: FileDiagnostics) => void>>();
// Whole-store readers (« Problèmes », status bar, explorer): `version` changes with every update.
const watchers = new Set<() => void>();
let version = 0;
let started = false;

function put(server: string, uri: string, diagnostics: LspDiagnostic[]) {
  let byServer = store.get(uri);
  if (!byServer) store.set(uri, byServer = new Map());
  if (diagnostics.length) byServer.set(server, diagnostics);
  else byServer.delete(server);
  if (!byServer.size) store.delete(uri);
  for (const l of listeners.get(uri) ?? []) l(byServer);
  version++;
  for (const w of watchers) w();
}

function start(windowLabel: string) {
  started = true;
  const fresh = new Set<string>();
  void onCore(windowLabel, (e) => {
    if (e.type !== "diagnostics") return;
    fresh.add(`${e.server} ${e.uri}`);
    put(e.server, e.uri, e.diagnostics);
  }).then(() => core.lspDiagnostics()).then((all) => {
    // Events received meanwhile are newer than this snapshot.
    for (const d of all) if (!fresh.has(`${d.server} ${d.uri}`)) put(d.server, d.uri, d.diagnostics);
  }).catch((e) => console.error("diagnostics not loaded", e));
}

/** Every diagnostic of the window: URI → server → diagnostics. Read it after `useDiagnosticsVersion`. */
export const diagnosticsStore: ReadonlyMap<string, FileDiagnostics> = store;

/** Re-renders when any diagnostic changes; the number changes with them (a `useMemo` key). */
export function useDiagnosticsVersion(windowLabel: string): number {
  const subscribe = useCallback((l: () => void) => {
    if (!started) start(windowLabel);
    watchers.add(l);
    return () => void watchers.delete(l);
  }, [windowLabel]);
  return useSyncExternalStore(subscribe, () => version);
}

export function diagnosticsFeed(windowLabel: string): DiagnosticsFeed {
  if (!started) start(windowLabel);
  return (uri, listener) => {
    let set = listeners.get(uri);
    if (!set) listeners.set(uri, set = new Set());
    set.add(listener);
    listener(store.get(uri) ?? new Map());
    return () => void set.delete(listener);
  };
}
