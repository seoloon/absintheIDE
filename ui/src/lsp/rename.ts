import { Facet } from "@codemirror/state";
import type { Command, EditorView } from "@codemirror/view";
import { LSPPlugin } from "@codemirror/lsp-client";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { DialogsValue } from "@coresys/cscl-ui";

// The library's rename ignores `documentChanges` and files that are not open: ours asks the server, shows
// how much will change, and lets the core apply the edit to every file (ADR 0007).

interface Position { line: number; character: number }
interface Range { start: Position; end: Position }
interface WorkspaceEdit {
  changes?: Record<string, unknown[]>;
  documentChanges?: { textDocument?: { uri: string }; edits?: unknown[]; kind?: string; uri?: string }[];
}

/** The window's dialogs (cscl-ui), for commands that ask the user. */
export const lspDialogs = Facet.define<DialogsValue, DialogsValue | null>({ combine: (v) => v[0] ?? null });

/** Applies a `WorkspaceEdit` in this window's project, whole or not at all (rejects with the reason).
 * `invoke` rather than `lib/core`: this module stays importable by `node --test`. */
export const applyEdit = (edit: unknown) => invoke<{ files: number; edits: number }>("lsp_apply_edit", { window: getCurrentWebviewWindow().label, edit });

const plural = (n: number, word: string) => `${n} ${word}${n > 1 ? "s" : ""}`;

/** « 3 modifications dans 2 fichiers ». File creations or renames count as files (the core refuses them). */
export function editSummary(edit: WorkspaceEdit): string {
  const files = new Set<string>();
  let edits = 0;
  if (edit.documentChanges) {
    for (const c of edit.documentChanges) {
      files.add(c.textDocument?.uri ?? c.uri ?? "");
      edits += c.edits?.length ?? 1;
    }
  } else {
    for (const [uri, list] of Object.entries(edit.changes ?? {})) {
      files.add(uri);
      edits += list.length;
    }
  }
  return `${plural(edits, "modification")} dans ${plural(files.size, "fichier")}`;
}

async function rename(view: EditorView, plugin: LSPPlugin, dialogs: DialogsValue) {
  const { client } = plugin;
  client.sync();
  const head = view.state.selection.main.head;
  const textDocument = { uri: plugin.uri };
  const position = plugin.toPosition(head);
  const word = view.state.wordAt(head);
  let current = word ? view.state.sliceDoc(word.from, word.to) : "";
  const provider = client.serverCapabilities?.renameProvider;
  if (typeof provider === "object" && provider.prepareProvider) {
    type Prepared = Range | { range: Range; placeholder: string } | { defaultBehavior: boolean } | null;
    const prepared = await client.request<object, Prepared>("textDocument/prepareRename", { textDocument, position });
    if (!prepared) throw new Error(NOTHING);
    if ("placeholder" in prepared) current = prepared.placeholder;
    else if ("start" in prepared) current = view.state.sliceDoc(plugin.fromPosition(prepared.start), plugin.fromPosition(prepared.end));
  }
  const name = await dialogs.prompt({ title: "Renommer", label: "Nouveau nom", initialValue: current, confirmLabel: "Renommer" });
  if (!name || name === current) return;
  const edit = await client.request<object, WorkspaceEdit | null>("textDocument/rename", { textDocument, position, newName: name });
  if (!edit) throw new Error("le serveur n'a rien à modifier");
  const ok = await dialogs.confirm({
    title: `Renommer « ${current} » en « ${name} » ?`,
    body: `${editSummary(edit)}. Les fichiers qui ne sont pas ouverts sont enregistrés.`,
    confirmLabel: "Renommer",
    destructive: false,
  });
  if (ok === true) await applyEdit(edit);
}

const NOTHING = "Aucun symbole à renommer ici";

/** F2: renames the symbol at the cursor in every file, after a preview. */
export const renameSymbol: Command = (view) => {
  const plugin = LSPPlugin.get(view);
  const dialogs = view.state.facet(lspDialogs);
  if (!plugin || !dialogs || !plugin.client.serverCapabilities?.renameProvider) return false;
  rename(view, plugin, dialogs).catch((e) => {
    // ContentModified (-32801): the server is still loading or the text changed; asking again is enough.
    if (e?.code === -32801) return;
    // rust-analyzer: « No references found at position » when the cursor is on no symbol.
    const nothing = e?.message === NOTHING || /no references found/i.test(e?.message ?? "");
    plugin.reportError(nothing ? NOTHING : "Renommage impossible", e?.message === NOTHING ? "" : e);
  });
  return true;
};
