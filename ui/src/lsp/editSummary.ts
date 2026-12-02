/** A `WorkspaceEdit` as far as counting goes. */
export interface WorkspaceEdit {
  changes?: Record<string, unknown[]>;
  documentChanges?: { textDocument?: { uri: string }; edits?: unknown[]; kind?: string; uri?: string }[];
}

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
