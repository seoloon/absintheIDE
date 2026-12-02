/** What the status bar shows about the focused editor of this window. */
export interface EditorStatus { line: number; col: number; indent: string; lineEnding: string; language: string; latency?: { p50: number; p95: number; n: number } }

let current: EditorStatus | null = null;
let owner: object | null = null;
const listeners = new Set<() => void>();

/** `from`: the editor reporting, so that only it can clear its status later. */
export function setEditorStatus(s: EditorStatus | null, from: object | null = null) {
  current = s;
  owner = s ? from : null;
  listeners.forEach((l) => l());
}

/** The editor `from` is gone (closed or moved away): clear the status if it is still the one shown. */
export function clearEditorStatus(from: object) {
  if (owner === from) setEditorStatus(null);
}

export const editorStatus = () => current;

export function subscribeEditorStatus(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
