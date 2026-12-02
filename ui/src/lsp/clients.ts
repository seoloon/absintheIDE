import { LSPClient } from "@codemirror/lsp-client";
import { core, onCore } from "../lib/core";
import type { DiagnosticsFeed, FileDiagnostics, LspDiagnostic } from "./diagnostics";
import { coreTransport } from "./transport";
import { CoreWorkspace, uriToPath, viewFor } from "./workspace";
import { sanitizeHTML } from "./sanitize";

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
let started = false;

function put(server: string, uri: string, diagnostics: LspDiagnostic[]) {
  let byServer = store.get(uri);
  if (!byServer) store.set(uri, byServer = new Map());
  if (diagnostics.length) byServer.set(server, diagnostics);
  else byServer.delete(server);
  for (const l of listeners.get(uri) ?? []) l(byServer);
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
  });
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
