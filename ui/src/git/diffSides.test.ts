import { test } from "node:test";
import assert from "node:assert/strict";
import { diffActions, diffFileName, diffTitle, editable, savable, sideLabel, type DiffSide } from "./diffSides.ts";

test("titles_and_editability", () => {
  const head: DiffSide = { kind: "rev", rev: "HEAD", path: "crates/core/src/workspace.rs" };
  const index: DiffSide = { kind: "rev", rev: "INDEX", path: "crates/core/src/workspace.rs" };
  const work: DiffSide = { kind: "worktree", path: "C:\\p\\crates\\core\\src\\workspace.rs" };
  const clip: DiffSide = { kind: "text", label: "Presse-papiers", text: "x" };
  assert.equal(diffTitle(head, index), "HEAD ↔ index");
  assert.equal(diffTitle(index, work), "index ↔ copie de travail");
  assert.equal(diffTitle({ kind: "rev", rev: ":2", path: "a" }, { kind: "rev", rev: ":3", path: "a" }), "nôtre ↔ leur");
  assert.equal(sideLabel({ kind: "rev", rev: "0123456789abcdef0123456789abcdef01234567", path: "a" }), "0123456");
  assert.equal(sideLabel({ kind: "rev", rev: "0123456789abcdef0123456789abcdef01234567^", path: "a" }), "0123456^");
  assert.equal(sideLabel({ kind: "rev", rev: "feature/x", path: "a" }), "feature/x");
  assert.equal(sideLabel({ kind: "file", path: "/tmp/other.rs" }), "other.rs");
  assert.equal(sideLabel(clip), "Presse-papiers");
  assert.equal(diffFileName(head, index), "workspace.rs");
  assert.equal(diffFileName(clip, work), "workspace.rs");
  // Only the working copy is edited; the others are read-only.
  assert.deepEqual([head, index, work, clip].map(editable), [false, false, true, false]);
  // The clipboard is never written with the layout.
  assert.deepEqual([head, work, clip].map(savable), [true, true, false]);
  // index ↔ copie de travail: stage and discard; HEAD ↔ index: unstage; HEAD ↔ copie de travail: discard only.
  assert.deepEqual(diffActions(index, work), { file: "stage", block: ["discard", "stage"] });
  assert.deepEqual(diffActions(head, index), { file: "unstage", block: ["unstage"] });
  assert.deepEqual(diffActions(head, work), { file: null, block: ["discard"] });
  assert.deepEqual(diffActions(clip, head), { file: null, block: [] });
});
