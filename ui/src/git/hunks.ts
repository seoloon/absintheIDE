import { Change, Chunk, diff, type DiffConfig } from "@codemirror/merge";
import { Text } from "@codemirror/state";

/** Blocks between two texts, with CodeMirror's line breaks (`\r\n` and a lone `\r` read as `\n`, as an editor holds
 * them). */
export const lf = (text: string) => text.replace(/\r\n?/g, "\n");
export const toText = (text: string) => Text.of(lf(text).split("\n"));

const keepEnds = (s: string) => (s ? s.split(/(?<=\n)/) : []);
// One character per distinct line, surrogates skipped (CodeMirror's diff never splits a pair).
const MAX_LINES = 0xffff - 0x800;

// The character diff inside blocks (the highlight) only for blocks this small, and this much text per diff: a file
// reformatted throughout is one big block, re-diffed at each keystroke (`Chunk.updateB`).
const REFINE_BLOCK = 2_000;
const REFINE_TOTAL = 100_000;

/** The pairs of equal lines (`[line of a, line of b]`, ascending) of a longest common subsequence of `sa` and `sb` (one
 * symbol per line). A line found on one side only can be in none: left out before Myers (the « unique lines » step of
 * patience diffs), so a file whose lines all changed costs a pass, not D². */
function matchedLines(sa: string, sb: string): [number, number][] {
  const inA = new Set(sa), inB = new Set(sb);
  const keptA: number[] = [], keptB: number[] = [];
  for (let i = 0; i < sa.length; i++) if (inB.has(sa[i])) keptA.push(i);
  for (let j = 0; j < sb.length; j++) if (inA.has(sb[j])) keptB.push(j);
  const fa = keptA.map((i) => sa[i]).join(""), fb = keptB.map((j) => sb[j]).join("");
  const pairs: [number, number][] = [];
  let x = 0, y = 0;
  const equalUpTo = (toX: number, toY: number) => { while (x < toX && y < toY) pairs.push([keptA[x++], keptB[y++]]); };
  // Guarded only: a line diff of 10,000 lines takes a few milliseconds.
  for (const c of diff(fa, fb, { timeout: 1000 })) {
    equalUpTo(c.fromA, c.fromB);
    [x, y] = [c.toA, c.toB];
  }
  equalUpTo(fa.length, fb.length);
  return pairs;
}

/** A line diff (each line one symbol, Myers on the lines both sides have), then, when `refine`, a character diff inside
 * each small block for the highlight. `@codemirror/merge`'s own diff counts characters: past `scanLimit` it made the
 * whole middle of a file one block, and « Indexer / Rejeter le bloc » acted on far more than one change. */
function lineDiff(a: string, b: string, refine: boolean): readonly Change[] {
  const la = keepEnds(a), lb = keepEnds(b);
  const inA = new Set(la), inB = new Set(lb);
  // Only lines both sides have can match (`matchedLines`): one symbol each. A line of one side only is "\0" (A) or
  // "\x01" (B), never on the other side, so files of tens of thousands of changed lines stay under the limit.
  const ids = new Map<string, string>();
  const sym = (l: string, other: Set<string>, alone: string) => {
    if (!other.has(l)) return alone;
    let c = ids.get(l);
    if (c === undefined) { const n = ids.size + 2; c = String.fromCharCode(n < 0xd800 ? n : n + 0x800); ids.set(l, c); }
    return c;
  };
  const sa = la.map((l) => sym(l, inB, "\0")).join(""), sb = lb.map((l) => sym(l, inA, "\x01")).join("");
  if (ids.size + 2 > MAX_LINES) return diff(a, b, { scanLimit: 500, timeout: 1000 });
  const offsets = (lines: string[]) => { const o = [0]; for (const l of lines) o.push(o[o.length - 1] + l.length); return o; };
  const oa = offsets(la), ob = offsets(lb);
  const out: Change[] = [];
  let budget = REFINE_TOTAL;
  const block = (lineA: number, endA: number, lineB: number, endB: number) => {
    if (lineA === endA && lineB === endB) return;
    const [fA, tA, fB, tB] = [oa[lineA], oa[endA], ob[lineB], ob[endB]];
    const size = tA - fA + tB - fB;
    if (!refine || fA === tA || fB === tB || size > REFINE_BLOCK || size > budget) { out.push(new Change(fA, tA, fB, tB)); return; }
    budget -= size;
    for (const d of diff(a.slice(fA, tA), b.slice(fB, tB), { scanLimit: 500 })) out.push(new Change(d.fromA + fA, d.toA + fA, d.fromB + fB, d.toB + fB));
  };
  let [pa, pb] = [0, 0];
  for (const [i, j] of matchedLines(sa, sb)) {
    block(pa, i, pb, j);
    [pa, pb] = [i + 1, j + 1];
  }
  block(pa, la.length, pb, lb.length);
  return out;
}

/** The diff every site uses (diff panel, editor margin, staging), so a block acted on is the block shown. */
export const DIFF_CONFIG: DiffConfig = { override: (a, b) => lineDiff(a, b, true) };
/** The same blocks without the highlight inside them: the editor's margin, re-diffed at each keystroke. */
export const LINE_DIFF_CONFIG: DiffConfig = { override: (a, b) => lineDiff(a, b, false) };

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
