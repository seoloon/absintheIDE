import { Change, Chunk, diff, type DiffConfig } from "@codemirror/merge";
import { Text } from "@codemirror/state";

/** Blocks between two texts, with CodeMirror's line breaks (`\r\n` and a lone `\r` read as `\n`, as an editor holds
 * them). */
export const lf = (text: string) => text.replace(/\r\n?/g, "\n");
export const toText = (text: string) => Text.of(lf(text).split("\n"));

const keepEnds = (s: string) => (s ? s.split(/(?<=\n)/) : []);
// One character per distinct line, surrogates skipped (CodeMirror's diff never splits a pair).
const MAX_LINES = 0xffff - 0x800;

/** A line diff (each line one symbol, Myers on the symbols), then a character diff inside each changed block for the
 * highlight. `@codemirror/merge`'s own diff counts characters: past `scanLimit` it made the whole middle of a file one
 * block, and « Indexer / Rejeter le bloc » acted on far more than one change. */
function lineDiff(a: string, b: string): readonly Change[] {
  const la = keepEnds(a), lb = keepEnds(b);
  const ids = new Map<string, string>();
  const sym = (l: string) => {
    let c = ids.get(l);
    if (c === undefined) { const n = ids.size; c = String.fromCharCode(n < 0xd800 ? n : n + 0x800); ids.set(l, c); }
    return c;
  };
  const sa = la.map(sym).join(""), sb = lb.map(sym).join("");
  if (ids.size > MAX_LINES) return diff(a, b, { scanLimit: 500, timeout: 1000 });
  const offsets = (lines: string[]) => { const o = [0]; for (const l of lines) o.push(o[o.length - 1] + l.length); return o; };
  const oa = offsets(la), ob = offsets(lb);
  const out: Change[] = [];
  // Guarded only: a line diff of 10,000 lines takes a few milliseconds.
  for (const c of diff(sa, sb, { timeout: 1000 })) {
    const [fA, tA, fB, tB] = [oa[c.fromA], oa[c.toA], ob[c.fromB], ob[c.toB]];
    if (fA === tA || fB === tB) { out.push(new Change(fA, tA, fB, tB)); continue; }
    for (const d of diff(a.slice(fA, tA), b.slice(fB, tB), { scanLimit: 500 })) out.push(new Change(d.fromA + fA, d.toA + fA, d.fromB + fB, d.toB + fB));
  }
  return out;
}

/** The diff every site uses (diff panel, editor margin, staging), so a block acted on is the block shown. */
export const DIFF_CONFIG: DiffConfig = { override: lineDiff };

export const chunksOf = (a: string, b: string, conf: DiffConfig = DIFF_CONFIG): readonly Chunk[] => Chunk.build(toText(a), toText(b), conf);

/** `target` with `chunk`'s lines replaced by `source`'s (both with `\n` breaks; `chunk`'s A side is `source` when
 * `sourceIsA`). Same arithmetic as `@codemirror/merge`'s accept / reject: a chunk's end may lie one past the text. */
function replaced(source: string, target: string, chunk: Chunk, sourceIsA: boolean): { from: number; to: number; insert: string } {
  const [sFrom, sTo, tFrom, tTo] = sourceIsA ? [chunk.fromA, chunk.toA, chunk.fromB, chunk.toB] : [chunk.fromB, chunk.toB, chunk.fromA, chunk.toA];
  let insert = source.slice(sFrom, Math.max(sFrom, sTo - 1));
  if (sFrom !== sTo && tTo <= target.length) insert += "\n";
  return { from: tFrom, to: Math.min(target.length, tTo), insert };
}

interface Line { norm: number; raw: number; len: number; sep: string }

/** `text`'s lines as CodeMirror splits them: where each starts in the `\n` text and in `text`, and its own ending. */
function linesOf(text: string): Line[] {
  const out: Line[] = [];
  const re = /\r\n|\r|\n/g;
  let norm = 0, raw = 0;
  for (;;) {
    const m = re.exec(text);
    const end = m ? m.index : text.length;
    out.push({ norm, raw, len: end - raw, sep: m ? m[0] : "" });
    if (!m) return out;
    norm += end - raw + 1;
    raw = end + m[0].length;
  }
}

/** The line holding `offset` of the `\n` text. */
const lineAt = (lines: Line[], offset: number) => {
  let k = lines.length - 1;
  while (k > 0 && lines[k].norm > offset) k--;
  return k;
};

/** An offset of the `\n` text, in the original text (past a line's text: past its whole ending). */
function rawOffset(lines: Line[], offset: number): number {
  const l = lines[lineAt(lines, offset)];
  const within = offset - l.norm;
  return l.raw + (within <= l.len ? within : l.len + l.sep.length);
}

/** `original` with `chunk`'s lines replaced by `other`'s, byte for byte everywhere else: each untouched line keeps its
 * own ending (a file may mix them; a lone `\r` stays). Inserted lines take `other`'s own endings when it has real ones
 * (HEAD's, the index's), else the ending of the line they replace or follow (an editor's text has only `\n`). */
function rewrite(original: string, other: string, chunk: Chunk, otherIsA: boolean): string {
  const target = linesOf(original);
  const c = replaced(lf(other), lf(original), chunk, otherIsA);
  const [from, to] = [rawOffset(target, c.from), rawOffset(target, c.to)];
  const at = lineAt(target, c.from);
  // Replaced lines: the first one's ending; lines only added: the ending of the line before them.
  const eol = (c.from === c.to ? target[at - 1]?.sep : target[at].sep) || target[at].sep || target[at - 1]?.sep || target.find((l) => l.sep)?.sep || (/\r\n/.test(other) ? "\r\n" : "\n");
  let insert = c.insert.replace(/\n/g, eol);
  if (c.insert && /\r/.test(other)) {
    const source = linesOf(other);
    const [sFrom, sTo] = otherIsA ? [chunk.fromA, chunk.toA] : [chunk.fromB, chunk.toB];
    const last = Math.max(sFrom, sTo - 1);
    // `other`'s bytes for its lines; the break `replaced` adds after the last one, in the ending of that line.
    const body = other.slice(rawOffset(source, sFrom), rawOffset(source, last));
    insert = body + (c.insert.endsWith("\n") ? source[lineAt(source, last)].sep || eol : "");
  }
  return original.slice(0, from) + insert + original.slice(to);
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
