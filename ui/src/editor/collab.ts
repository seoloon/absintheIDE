import { ChangeSet, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { collab, getSyncedVersion, receiveUpdates, sendableUpdates } from "@codemirror/collab";
import { invoke } from "@tauri-apps/api/core";

interface WireUpdate { clientID: string; changes: unknown }

/** Every editor view of this window, waiting for its local edits to reach the core. */
const flushers = new Set<() => Promise<void>>();

/** Resolves once every local edit of every editor of this window has reached the core (before an LSP request). */
export const flushAll = (): Promise<void> => Promise.all([...flushers].map((f) => f())).then(() => {});

/** Keeps this view in sync with the core's authoritative document (`@codemirror/collab` protocol).
 * One push or pull at a time; a refused push pulls, rebases, then pushes again.
 * `onTooOld`: the core no longer keeps the updates this view misses; the view must reopen the snapshot. */
export function coreCollab(workspace: number, doc: number, startVersion: number, onTooOld: () => void): {
  extension: Extension;
  pull: (view: EditorView) => void;
  /** Resolves once every local edit made so far has reached the core (before saving). */
  flush: (view: EditorView) => Promise<void>;
} {
  let running: Promise<void> | null = null;
  let again = false;
  let tooOld = false;

  const pullNow = async (view: EditorView) => {
    const updates = await invoke<WireUpdate[] | null>("pull_updates", { workspace, doc, version: getSyncedVersion(view.state) });
    if (updates === null) {
      tooOld = true;
      onTooOld();
    } else if (updates.length) {
      view.dispatch(receiveUpdates(view.state, updates.map((u) => ({ clientID: u.clientID, changes: ChangeSet.fromJSON(u.changes) }))));
    }
  };

  const sync = (view: EditorView): Promise<void> => {
    if (running) { again = true; return running; }
    running = (async () => {
      try {
        do {
          again = false;
          const pending = sendableUpdates(view.state);
          if (pending.length) {
            const accepted = await invoke<boolean>("push_updates", {
              workspace, doc,
              version: getSyncedVersion(view.state),
              updates: pending.map((u) => ({ clientID: u.clientID, changes: u.changes.toJSON() })),
            });
            // Our own accepted updates come back through pull and are recognised by clientID.
            await pullNow(view);
            if (!accepted && sendableUpdates(view.state).length) again = true;
          } else {
            await pullNow(view);
          }
        } while (again && !tooOld);
      } catch (e) {
        console.error("document sync failed", e);
      } finally {
        running = null;
      }
    })();
    return running;
  };

  const flush = async (view: EditorView) => {
    // Bounded: a failing sync (logged above) must not spin forever.
    for (let i = 0; i < 5 && !tooOld && (running || sendableUpdates(view.state).length); i++) await (running ?? sync(view));
  };

  const plugin = ViewPlugin.fromClass(class {
    private flusher = () => flush(this.view);
    constructor(private view: EditorView) { flushers.add(this.flusher); }
    update(u: ViewUpdate) {
      if (u.docChanged && sendableUpdates(u.state).length) void sync(this.view);
    }
    destroy() { flushers.delete(this.flusher); }
  });

  return { extension: [collab({ startVersion, clientID: crypto.randomUUID() }), plugin], pull: (view) => void sync(view), flush };
}
