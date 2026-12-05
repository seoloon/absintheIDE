import { test } from "node:test";
import assert from "node:assert/strict";
import { Text } from "@codemirror/state";
import { chunksOf, discardHunk, stageHunk, unstageHunk } from "./hunks.ts";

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
