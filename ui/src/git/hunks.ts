import { Chunk, type DiffConfig } from "@codemirror/merge";
import { Text } from "@codemirror/state";

/** Blocks between two texts, with CodeMirror's line breaks (`\r\n` read as `\n`, as an editor holds them). */
export const lf = (text: string) => text.replace(/\r\n?/g, "\n");
export const toText = (text: string) => Text.of(lf(text).split("\n"));
export const chunksOf = (a: string, b: string, conf: DiffConfig = { scanLimit: 500 }): readonly Chunk[] => Chunk.build(toText(a), toText(b), conf);

/** The line ending a rewritten text keeps: its own, else the other side's (a new file). */
const eolOf = (text: string, other: string) => (/\r\n/.test(text || other) ? "\r\n" : "\n");

/** `target` with `chunk`'s lines replaced by `source`'s (both with `\n` breaks; `chunk`'s A side is `source` when
 * `sourceIsA`). Same arithmetic as `@codemirror/merge`'s accept / reject: a chunk's end may lie one past the text. */
function replaced(source: string, target: string, chunk: Chunk, sourceIsA: boolean): { from: number; to: number; insert: string } {
  const [sFrom, sTo, tFrom, tTo] = sourceIsA ? [chunk.fromA, chunk.toA, chunk.fromB, chunk.toB] : [chunk.fromB, chunk.toB, chunk.fromA, chunk.toA];
  let insert = source.slice(sFrom, Math.max(sFrom, sTo - 1));
  if (sFrom !== sTo && tTo <= target.length) insert += "\n";
  return { from: tFrom, to: Math.min(target.length, tTo), insert };
}

function rewrite(original: string, other: string, chunk: Chunk, otherIsA: boolean): string {
  const [target, source] = [lf(original), lf(other)];
  const c = replaced(source, target, chunk, otherIsA);
  const text = target.slice(0, c.from) + c.insert + target.slice(c.to);
  // shortcut: a file mixing line endings gets the first one everywhere; keep each line's own if that matters.
  return eolOf(original, other) === "\r\n" ? text.replace(/\n/g, "\r\n") : text;
}

/** The index's new content once `chunk` (index = A, working copy = B) is staged. */
export const stageHunk = (indexText: string, worktreeText: string, chunk: Chunk): string => rewrite(indexText, worktreeText, chunk, false);

/** The index's new content once `chunk` (HEAD = A, index = B) is unstaged: HEAD's lines back. */
export const unstageHunk = (headText: string, indexText: string, chunk: Chunk): string => rewrite(indexText, headText, chunk, true);

/** « Rejeter le bloc »: the change that puts `original`'s (A) lines back into the working copy `doc` (B), applied as a
 * local transaction (undone by Ctrl+Z). */
export const discardHunk = (original: string, doc: Text, chunk: Chunk) => replaced(lf(original), doc.toString(), chunk, true);

/** Lines of a side covered by a chunk (`+a −b` of the header). */
export function chunkLines(doc: Text, from: number, to: number): number {
  if (from === to) return 0;
  return doc.lineAt(Math.min(to, doc.length + 1) - 1).number - doc.lineAt(from).number + 1;
}
