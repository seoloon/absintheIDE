import { useSyncExternalStore } from "react";
import type { LspCommandId } from "../lsp/extensions";

/** Commands of each open editor, by panel id: menus and window shortcuts reach the editor of a tab.
 * `servers`: the language servers of the file (none: its LSP actions cannot run). */
export interface EditorCommands { save: () => void; find: () => void; lsp: (id: LspCommandId) => void; slintPreview: () => void; servers: string[] }

const editors = new Map<string, EditorCommands>();
const listeners = new Set<() => void>();
const changed = () => { for (const l of listeners) l(); };

export function registerEditor(panelId: string, commands: EditorCommands): () => void {
  editors.set(panelId, commands);
  changed();
  return () => { if (editors.get(panelId) === commands) { editors.delete(panelId); changed(); } };
}

export const editorCommands = (panelId: string | undefined): EditorCommands | undefined => (panelId ? editors.get(panelId) : undefined);

/** `editorCommands`, re-rendering once the editor has loaded its document (buttons that need its servers). */
export function useEditorCommands(panelId: string | undefined): EditorCommands | undefined {
  return useSyncExternalStore((l) => { listeners.add(l); return () => void listeners.delete(l); }, () => editorCommands(panelId));
}
