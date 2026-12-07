// What the composer sends besides its text (conception phase 4 §10): the context chips (current file, selection,
// a file's problems, a symbol), the `@` mentions and the agent's `/` commands typed in the field. Pure: tested.
import { baseName, pathToUri, relativePath } from "../lib/paths.ts";
import type { ContentBlock } from "./conversation.ts";
import { tr } from "../lib/i18n.ts";

/** Drag type of a project file (the explorer's rows, dropped on the composer): its absolute path. */
export const PATH_DRAG = "application/x-absinthe-path";

/** Paths are absolute; `from`/`to`: 1-based lines. `text`: what is sent (the selection, the problems as
 * `diagnosticText`). */
export type Chip =
  | { kind: "file"; path: string }
  | { kind: "selection"; path: string; from: number; to: number; text: string }
  | { kind: "problems"; path: string; text: string }
  | { kind: "symbol"; path: string; name: string; line: number };

const rel = (path: string, root: string) => relativePath(path, root).replace(/\\/g, "/");
const lines = (from: number, to: number) => (from === to ? `${from}` : `${from}–${to}`);

export function chipLabel(c: Chip): string {
  switch (c.kind) {
    case "file": return baseName(c.path);
    case "selection": return tr("contextChips.selection_l", { value: lines(c.from, c.to) });
    case "problems": return tr("contextChips.problems", { value: baseName(c.path) });
    case "symbol": return c.name;
  }
}

/** Two chips that say the same thing (the same file twice). */
export const sameChip = (a: Chip, b: Chip): boolean => JSON.stringify(a) === JSON.stringify(b);

/** The word being typed at `cursor` when it starts with `prefix` at the start of the text or after a space. */
function wordAt(text: string, cursor: number, prefix: string): { start: number; query: string } | null {
  const before = text.slice(0, cursor);
  const start = Math.max(before.lastIndexOf(" "), before.lastIndexOf("\n")) + 1;
  return before[start] === prefix ? { start, query: before.slice(start + 1) } : null;
}

/** An `@` mention being typed (files, symbols, « sélection », « problèmes du fichier »). */
export const mentionAt = (text: string, cursor: number) => wordAt(text, cursor, "@");

/** A `/` command being typed: only as the field's first word, while nothing follows it. */
export function commandAt(text: string, cursor: number): { start: number; query: string } | null {
  const w = wordAt(text, cursor, "/");
  return w && w.start === 0 && !/\s/.test(text.slice(cursor)) ? w : null;
}

/** The message's ACP blocks: the text, then each chip — a file as a link, the rest as text marked as data. */
export function promptBlocks(text: string, chips: readonly Chip[], root: string): ContentBlock[] {
  const blocks: ContentBlock[] = text.trim() ? [{ type: "text", text }] : [];
  for (const c of chips) {
    switch (c.kind) {
      case "file":
        blocks.push({ type: "resource_link", uri: pathToUri(c.path), name: rel(c.path, root) });
        break;
      case "selection":
        blocks.push({ type: "text", text: tr("contextChips.selection_of_lines", { value: rel(c.path, root), value2: lines(c.from, c.to), text: c.text }) });
        break;
      case "problems":
        blocks.push({ type: "text", text: tr("contextChips.problems_of", { value: rel(c.path, root), text: c.text }) });
        break;
      case "symbol":
        blocks.push({ type: "text", text: tr("contextChips.symbol_line", { name: c.name, value: rel(c.path, root), line: c.line }) });
        break;
    }
  }
  return blocks;
}
