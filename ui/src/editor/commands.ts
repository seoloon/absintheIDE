import type { LspCommandId } from "../lsp/extensions";

/** Commands of each open editor, by panel id: menus and window shortcuts reach the editor of a tab. */
export interface EditorCommands { save: () => void; find: () => void; lsp: (id: LspCommandId) => void; slintPreview: () => void }

const editors = new Map<string, EditorCommands>();

export function registerEditor(panelId: string, commands: EditorCommands): () => void {
  editors.set(panelId, commands);
  return () => { if (editors.get(panelId) === commands) editors.delete(panelId); };
}

export const editorCommands = (panelId: string | undefined): EditorCommands | undefined => (panelId ? editors.get(panelId) : undefined);
