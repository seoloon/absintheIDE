import { ChangeSet } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { isolateHistory } from "@codemirror/commands";
import { getSyncedVersion, sendableUpdates } from "@codemirror/collab";
import { LSPPlugin } from "@codemirror/lsp-client";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { flushAll } from "../editor/collab";
import { openUris, openView, uriToPath } from "./workspace";
import { tr } from "../lib/i18n.ts";

/** Changes the core validated for a document this window shows: applied here, so that Ctrl+Z undoes them. */
export interface LocalEdit { workspace: number; doc: number; uri: string; version: number; changes: unknown[] }
export interface EditOutcome { files: number; edits: number; local: LocalEdit[]; unsaved: string[] }

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Applies `l` to this window's editor as one local, undoable transaction (then pushed like typing). The
 * change sets were made on version `l.version`: moved over what the document took since (another window,
 * keystrokes pushed meanwhile) and over local edits not yet pushed. `false`: no editor, or never caught up.
 * `prefer`: the editor that asked, when it shows the file (Ctrl+Z there undoes it). */
export async function applyLocally(l: LocalEdit, prefer?: EditorView): Promise<boolean> {
  const made = l.changes.map((c) => ChangeSet.fromJSON(c)).reduce((a, b) => a.compose(b));
  for (let tries = 0; tries < 50; tries++) {
    const view = openView(l.uri, prefer);
    if (!view) return false;
    const synced = getSyncedVersion(view.state);
    // Behind the core: the editor is pulling (it is told of every change).
    if (synced < l.version) { await delay(20); continue; }
    const since = synced > l.version ? await invoke<{ changes: unknown }[] | null>("pull_updates", { workspace: l.workspace, doc: l.doc, version: l.version }) : [];
    if (!since) return false;
    const now = getSyncedVersion(view.state);
    if (now !== synced) continue; // moved during the request: again
    let changes = since.slice(0, now - l.version).reduce((c, u) => c.map(ChangeSet.fromJSON(u.changes)), made);
    for (const u of sendableUpdates(view.state)) changes = changes.map(u.changes);
    view.dispatch({ changes, userEvent: "input.lsp", annotations: isolateHistory.of("full") });
    return true;
  }
  return false;
}

/** Applies a `WorkspaceEdit` in this window's project: the core validates all of it (versions, ranges) and
 * applies it to the files this window does not show; the window applies the rest itself (undoable).
 * Problems (a file not written, an editor that changed meanwhile) are reported in `view`. */
export async function applyEdit(view: EditorView, edit: unknown): Promise<void> {
  // Keystrokes not yet pushed would make the versions the server saw look stale.
  await flushAll();
  const local = openUris();
  const outcome = await invoke<EditOutcome>("lsp_apply_edit", { window: getCurrentWebviewWindow().label, edit, local });
  // shortcut: a few ms separate the core's validation from these local edits; one that cannot catch up is reported.
  const missed: string[] = [];
  // A failure (document closed meanwhile: `pull_updates` refuses) is that file's only: the others are still applied.
  for (const l of outcome.local) if (!(await applyLocally(l, view).catch(() => false))) missed.push(uriToPath(l.uri));
  const problems = [
    ...outcome.unsaved.map((u) => tr("applyEdit.not_saved_left_open", { u })),
    ...missed.map((p) => tr("applyEdit.changed_meanwhile_not_modified", { p })),
  ];
  if (problems.length) LSPPlugin.get(view)?.reportError(tr("applyEdit.change_partly_applied"), { message: problems.join(" ; ") });
}
