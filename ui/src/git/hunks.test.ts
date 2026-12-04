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
  assert.equal(unstageHunk("a\r\nb\r\n", "a\nX\n", chunksOf("a\r\nb\r\n", "a\nX\n")[0]), "a\nb\n", "the index's own line ending");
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
