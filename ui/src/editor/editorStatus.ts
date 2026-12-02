/** What the status bar shows about the focused editor of this window. */
export interface EditorStatus { line: number; col: number; indent: string; lineEnding: string; language: string; latency?: { p50: number; p95: number; n: number } }

let current: EditorStatus | null = null;
const listeners = new Set<() => void>();

export function setEditorStatus(s: EditorStatus | null) {
  current = s;
  listeners.forEach((l) => l());
}

export const editorStatus = () => current;

export function subscribeEditorStatus(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
