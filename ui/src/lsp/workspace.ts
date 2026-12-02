import type { Text } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { LSPPlugin, Workspace, type LSPClient, type WorkspaceFile } from "@codemirror/lsp-client";

type WorkspaceFileUpdate = ReturnType<Workspace["syncFiles"]>[number];

/** Servers do not agree on Windows URIs (`file:///d%3A/…`, `file:///d:/…`): the core's spelling is `file:///D:/…`. */
export const normalizeUri = (uri: string): string =>
  uri.replace(/^file:\/\/\/([a-z])(?::|%3a)/i, (_, drive: string) => `file:///${drive.toUpperCase()}:`);

/** `file:///D:/a%20b/c.rs` → `D:\a b\c.rs`; `file:///p/c.rs` → `/p/c.rs`. */
export function uriToPath(uri: string): string {
  const path = decodeURIComponent(normalizeUri(uri).replace(/^file:\/\//, ""));
  return /^\/[A-Z]:/.test(path) ? path.slice(1).replace(/\//g, "\\") : path;
}

class CoreFile implements WorkspaceFile {
  version = 0;
  /** The first one is the main view: its changes are the ones the library tracks. */
  views: EditorView[] = [];
  constructor(public uri: string, public languageId: string, public doc: Text) {}
  getView(main?: EditorView): EditorView | null {
    return main && this.views.includes(main) ? main : this.views[0] ?? null;
  }
}

/** The files of one window's LSP client. The core opens, changes and closes documents on the server
 * itself (ADR 0007): no `didOpen`/`didClose` here, and the `didChange` the library derives from
 * `syncFiles` is ignored by the core, but keeps the library's position mappings right.
 * Several editors of the window may show the same file. */
export class CoreWorkspace extends Workspace {
  files: CoreFile[] = [];

  constructor(client: LSPClient, private display: (uri: string) => Promise<EditorView | null>) {
    super(client);
  }

  getFile(uri: string): CoreFile | null {
    const u = normalizeUri(uri);
    return this.files.find((f) => f.uri === u) ?? null;
  }

  syncFiles(): readonly WorkspaceFileUpdate[] {
    const result: WorkspaceFileUpdate[] = [];
    for (const file of this.files) {
      const plugin = file.views[0] && LSPPlugin.get(file.views[0]);
      if (!plugin) continue;
      // The other views show the same document (kept in sync by the core): only the main one is tracked.
      for (const v of file.views.slice(1)) LSPPlugin.get(v)?.clear();
      if (plugin.unsyncedChanges.empty) continue;
      result.push({ file, prevDoc: file.doc, changes: plugin.unsyncedChanges });
      file.doc = plugin.view.state.doc;
      file.version++;
      plugin.clear();
    }
    return result;
  }

  openFile(uri: string, languageId: string, view: EditorView): void {
    let file = this.getFile(uri);
    if (!file) this.files.push(file = new CoreFile(normalizeUri(uri), languageId, view.state.doc));
    file.views.push(view);
  }

  closeFile(uri: string, view: EditorView): void {
    const file = this.getFile(uri);
    if (!file) return;
    const wasMain = file.views[0] === view;
    file.views = file.views.filter((v) => v !== view);
    if (!file.views.length) {
      this.files = this.files.filter((f) => f !== file);
    } else if (wasMain) {
      file.doc = file.views[0].state.doc;
      file.version++;
      LSPPlugin.get(file.views[0])?.clear();
    }
  }

  // The core opens no `didOpen` for us: nothing to replay on connection.
  connected(): void {}

  displayFile(uri: string): Promise<EditorView | null> {
    return this.display(uri);
  }
}

/** Every code editor of this window by URI (with or without a language server): where `displayFile` lands. */
const views = new Map<string, Set<EditorView>>();
const waiters = new Map<string, ((v: EditorView) => void)[]>();

export function registerView(uri: string, view: EditorView): () => void {
  const u = normalizeUri(uri);
  let set = views.get(u);
  if (!set) views.set(u, set = new Set());
  set.add(view);
  for (const w of waiters.get(u) ?? []) w(view);
  waiters.delete(u);
  return () => { set.delete(view); if (!set.size) views.delete(u); };
}

/** The URIs this window has an editor for. */
export const openUris = (): string[] => [...views.keys()];

/** An editor of `uri` in this window, if there is one. */
export const openView = (uri: string): EditorView | undefined => views.get(normalizeUri(uri))?.values().next().value;

/** The editor of `uri` once it exists (null after `ms`). */
export function viewFor(uri: string, ms: number): Promise<EditorView | null> {
  const u = normalizeUri(uri);
  const existing = openView(u);
  if (existing) return Promise.resolve(existing);
  return new Promise((resolve) => {
    const done = (v: EditorView | null) => { clearTimeout(timer); resolve(v); };
    const timer = setTimeout(() => {
      waiters.set(u, (waiters.get(u) ?? []).filter((w) => w !== done));
      resolve(null);
    }, ms);
    waiters.set(u, [...(waiters.get(u) ?? []), done]);
  });
}
