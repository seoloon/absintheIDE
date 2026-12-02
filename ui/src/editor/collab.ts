import { ChangeSet, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { collab, getSyncedVersion, receiveUpdates, sendableUpdates } from "@codemirror/collab";
import { invoke } from "@tauri-apps/api/core";

interface WireUpdate { clientID: string; changes: unknown }

/** Keeps this view in sync with the core's authoritative document (`@codemirror/collab` protocol).
 * One push or pull at a time; a refused push pulls, rebases, then pushes again. */
export function coreCollab(workspace: number, doc: number, startVersion: number): { extension: Extension; pull: (view: EditorView) => void } {
  let busy = false;
  let again = false;

  const pullNow = async (view: EditorView) => {
    const updates = await invoke<WireUpdate[]>("pull_updates", { workspace, doc, version: getSyncedVersion(view.state) });
    if (updates.length) {
      view.dispatch(receiveUpdates(view.state, updates.map((u) => ({ clientID: u.clientID, changes: ChangeSet.fromJSON(u.changes) }))));
    }
  };

  const sync = async (view: EditorView) => {
    if (busy) { again = true; return; }
    busy = true;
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
      } while (again);
    } catch (e) {
      console.error("document sync failed", e);
    } finally {
      busy = false;
    }
  };

  const plugin = ViewPlugin.fromClass(class {
    constructor(private view: EditorView) {}
    update(u: ViewUpdate) {
      if (u.docChanged && sendableUpdates(u.state).length) void sync(this.view);
    }
  });

  return { extension: [collab({ startVersion, clientID: crypto.randomUUID() }), plugin], pull: (view) => void sync(view) };
}
