import { test } from "node:test";
import assert from "node:assert/strict";
import { ChangeSet, Text } from "@codemirror/state";
import { Chunk } from "@codemirror/merge";
import { DIFF_CONFIG, LINE_DIFF_CONFIG, chunksOf, discardHunk, stageHunk, unstageHunk } from "./hunks.ts";

const lines = (...l: string[]) => l.join("\n") + "\n";

test("stage_one_of_two_hunks", () => {
  const index = lines("a", "b", "c", "d", "e", "f", "g", "h", "i");
  const worktree = lines("a", "B", "c", "d", "e", "f", "g", "H", "i");
  const chunks = chunksOf(index, worktree);
  assert.equal(chunks.length, 2);
  // Only the first block reaches the index; the second stays in the working copy.
  assert.equal(stageHunk(index, worktree, chunks[0]), lines("a", "B", "c", "d", "e", "f", "g", "h", "i"));
  assert.equal(stageHunk(index, worktree, chunks[1]), lines("a", "b", "c", "d", "e", "f", "g", "H", "i"));
  // Lines added at the end of a file without a final newline.
  const added = "a\nb";
  const more = "a\nb\nc\nd";
  assert.equal(stageHunk(added, more, chunksOf(added, more)[0]), more);
  // A new file (empty index).
  assert.equal(stageHunk("", "x\ny\n", chunksOf("", "x\ny\n")[0]), "x\ny\n");
});

test("crlf_is_preserved", () => {
  // The index as git shows it (`autocrlf`: CRLF), the editor's text (always LF).
  const index = "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng\r\nh\r\n";
  const worktree = lines("a", "B", "B2", "c", "d", "e", "f", "g", "H");
  const chunks = chunksOf(index, worktree);
  assert.equal(chunks.length, 2);
  assert.equal(stageHunk(index, worktree, chunks[0]), "a\r\nB\r\nB2\r\nc\r\nd\r\ne\r\nf\r\ng\r\nh\r\n");
  assert.equal(unstageHunk("a\r\nb\r\n", "a\nX\n", chunksOf("a\r\nb\r\n", "a\nX\n")[0]), "a\nb\r\n", "HEAD's line back byte for byte, the index's others untouched");
});

test("mixed_eol_untouched_lines_keep_their_bytes", () => {
  // An index blob mixing CRLF and LF (autocrlf off, or git's « safer autocrlf » skipping it).
  const index = "a\r\nb\nc\r\nd\ne\r\nf\ng\r\nh\n";
  const worktree = lines("a", "B", "c", "d", "e", "f", "G", "h"); // the editor's text: \n only
  const chunks = chunksOf(index, worktree);
  assert.equal(chunks.length, 2);
  assert.equal(stageHunk(index, worktree, chunks[0]), "a\r\nB\nc\r\nd\ne\r\nf\ng\r\nh\n", "the replaced line keeps its own LF");
  assert.equal(stageHunk(index, worktree, chunks[1]), "a\r\nb\nc\r\nd\ne\r\nf\nG\r\nh\n", "the replaced line keeps its own CRLF");
  // Added lines take the ending of the line they replace.
  const more = lines("a", "b", "c", "d", "e", "f", "g", "g2", "h");
  assert.equal(stageHunk(index, more, chunksOf(index, more)[0]), "a\r\nb\nc\r\nd\ne\r\nf\ng\r\ng2\r\nh\n");
  // Unstaging puts HEAD's bytes back, the index's other lines untouched.
  const head = "a\nb\r\nc\n";
  const staged = "a\r\nX\nc\r\n";
  assert.equal(unstageHunk(head, staged, chunksOf(head, staged)[0]), "a\r\nb\r\nc\r\n");
});

test("lone_cr_is_kept", () => {
  // A lone \r is a line break for CodeMirror, not for the file: it must come back as \r.
  const index = "a\rb\nc\nd\ne\nf\ng\nh\n";
  const worktree = lines("a", "b", "c", "d", "e", "f", "g", "H");
  const chunks = chunksOf(index, worktree);
  assert.equal(chunks.length, 1);
  assert.equal(stageHunk(index, worktree, chunks[0]), "a\rb\nc\nd\ne\nf\ng\nH\n");
  // Every line of a lone-\r file untouched but the staged one.
  const cr = "1\r2\r3\r4\r5\r6\r7\r";
  const edited = "1\n2\nX\n4\n5\n6\n7\n";
  assert.equal(stageHunk(cr, edited, chunksOf(cr, edited)[0]), "1\r2\rX\r4\r5\r6\r7\r");
});

test("unstage_restores_head_lines", () => {
  const head = lines("x", "y", "z", "1", "2", "3", "4", "5");
  const index = lines("x", "Y", "z", "1", "2", "3", "4", "5", "NEW");
  const chunks = chunksOf(head, index);
  assert.equal(chunks.length, 2);
  assert.equal(unstageHunk(head, index, chunks[0]), lines("x", "y", "z", "1", "2", "3", "4", "5", "NEW"));
  assert.equal(unstageHunk(head, index, chunks[1]), lines("x", "Y", "z", "1", "2", "3", "4", "5"));
  // « Rejeter le bloc »: the working copy's block goes back to the original's lines.
  const doc = Text.of(["x", "Y", "z", "1", "2", "3", "4", "5", "NEW", ""]);
  const change = discardHunk(head, doc, chunks[0]);
  assert.equal(doc.replace(change.from, change.to ?? change.from, Text.of((change.insert ?? "").split("\n"))).toString(), lines("x", "y", "z", "1", "2", "3", "4", "5", "NEW"));
});

test("large_file_distant_edits_stay_separate_blocks", () => {
  // Past `scanLimit` the character diff fell back to « one block from the first change to the last »: staging it
  // staged the whole file. The line diff keeps every edit its own block, at every site (panel, margin, staging).
  const base = Array.from({ length: 3000 }, (_, i) => `ligne ${i} du fichier`);
  const edited = base.slice();
  edited[100] = "changée en haut";
  edited[2900] = "changée en bas";
  const index = base.join("\n") + "\n", worktree = edited.join("\n") + "\n";
  const chunks = chunksOf(index, worktree);
  assert.equal(chunks.length, 2);
  const staged = stageHunk(index, worktree, chunks[0]);
  assert.ok(staged.includes("changée en haut") && !staged.includes("changée en bas"), "the other block stays unstaged");
  assert.equal(chunksOf(staged, worktree).length, 1);
  // 10,000 lines, one change every 50 lines: 200 blocks, each staged alone.
  const big = Array.from({ length: 10_000 }, (_, i) => `const x${i} = ${i};`);
  const bigEdited = big.map((l, i) => (i % 50 === 25 ? l.replace("=", "= 1 +") : l));
  const bigChunks = chunksOf(big.join("\n") + "\n", bigEdited.join("\n") + "\n");
  assert.equal(bigChunks.length, 200);
  const one = stageHunk(big.join("\n") + "\n", bigEdited.join("\n") + "\n", bigChunks[0]);
  assert.equal(one.split("\n").filter((l, i) => l !== big[i] && i < 10_000).length, 1);
});

test("a_file_of_tens_of_thousands_of_changed_lines_keeps_its_blocks", () => {
  // 50,000 lines, every other one changed: 75,000 distinct lines, past one symbol each. Only the 25,000 both sides
  // have need one: still a line diff, one block per change (the old fallback made it 1 block).
  const base = Array.from({ length: 50_000 }, (_, i) => `ligne ${i}`);
  const edited = base.map((l, i) => (i % 2 ? `${l} changée` : l));
  assert.equal(chunksOf(base.join("\n") + "\n", edited.join("\n") + "\n").length, 25_000);
});

test("a_keystroke_in_a_broadly_changed_file_stays_cheap", () => {
  // A file reformatted (every line reindented), then edited before staging: the margin re-diffs the block around each
  // keystroke (`Chunk.updateB`). Budget 16 ms at 10,000 lines; the bound here is generous (slow test machines).
  const keystroke = (n: number, conf: Parameters<typeof Chunk.build>[2]) => {
    const lines = Array.from({ length: n }, (_, i) => `let value_${i} = compute(${i}, "texte ${i % 97}");`);
    const index = Text.of([...lines, ""]);
    let doc = Text.of([...lines.map((l) => `    ${l}`), ""]);
    let chunks = Chunk.build(index, doc, conf);
    const times: number[] = [];
    for (let k = 0; k < 7; k++) {
      const at = doc.line(Math.floor(n / 2) + k).from + 6;
      const changes = ChangeSet.of({ from: at, insert: "x" }, doc.length);
      const next = changes.apply(doc);
      const t0 = performance.now();
      chunks = Chunk.updateB(chunks, index, next, changes, conf);
      times.push(performance.now() - t0);
      doc = next;
    }
    times.sort((a, b) => a - b);
    return { median: times[3], chunks };
  };
  for (const [n, bound] of [[2_000, 40], [5_000, 60], [10_000, 80]] as const) {
    for (const conf of [DIFF_CONFIG, LINE_DIFF_CONFIG]) {
      const { median, chunks } = keystroke(n, conf);
      console.log(`${n} lines, ${conf === DIFF_CONFIG ? "panel" : "margin"}: keystroke ${median.toFixed(1)} ms, ${chunks.length} block(s)`);
      assert.ok(median < bound, `${n} lines: ${median.toFixed(1)} ms`);
    }
  }
  // Blocks stay exact: every other line changed, 10,000 lines → 5,000 blocks, staging one changes one line.
  const base = Array.from({ length: 10_000 }, (_, i) => `const x${i} = ${i};`);
  const edited = base.map((l, i) => (i % 2 ? l.replace("=", "= 1 +") : l));
  const t0 = performance.now();
  const blocks = chunksOf(base.join("\n") + "\n", edited.join("\n") + "\n");
  console.log(`10000 lines, every other line changed: ${blocks.length} blocks built in ${(performance.now() - t0).toFixed(1)} ms`);
  assert.equal(blocks.length, 5_000);
  const staged = stageHunk(base.join("\n") + "\n", edited.join("\n") + "\n", blocks[1]).split("\n");
  assert.deepEqual(staged.flatMap((l, i) => (l !== base[i] && i < 10_000 ? [i] : [])), [3]);
});
