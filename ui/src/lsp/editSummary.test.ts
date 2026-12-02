import { test } from "node:test";
import assert from "node:assert/strict";
import { editSummary } from "./editSummary.ts";

const e = { range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } }, newText: "x" };

test("rename_preview_counts_edits_and_files", () => {
  assert.equal(editSummary({ changes: { "file:///a.rs": [e, e], "file:///b.rs": [e] } }), "3 modifications dans 2 fichiers");
  // One file edited twice in sequence is one file.
  const doc = (uri: string, n: number) => ({ textDocument: { uri }, edits: Array(n).fill(e) });
  assert.equal(editSummary({ documentChanges: [doc("file:///a.rs", 1), doc("file:///a.rs", 1)] }), "2 modifications dans 1 fichier");
  assert.equal(editSummary({ documentChanges: [doc("file:///a.rs", 1)], changes: { "file:///a.rs": [e] } }), "1 modification dans 1 fichier", "documentChanges win, as in the core");
});
