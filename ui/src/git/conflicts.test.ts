import { test } from "node:test";
import assert from "node:assert/strict";
import { findConflicts, resolveConflict } from "./conflicts.ts";

test("parses_diff3_and_nested_markers", () => {
  const text = [
    "before",
    "<<<<<<< HEAD",
    "ours",
    "||||||| base",
    "base",
    "=======",
    "theirs",
    ">>>>>>> feature",
    "middle",
    "======= not a marker outside a conflict",
    "=======",
    "<<<<<<< HEAD",
    "<<<<<<<< Temporary merge branch 1",
    "inner ours",
    "========",
    "inner theirs",
    ">>>>>>>> Temporary merge branch 2",
    "=======",
    "outer theirs",
    ">>>>>>> other",
    "<<<<<<< unclosed",
    "after",
  ].join("\n");
  const at = (s: string) => text.indexOf(s);
  const conflicts = findConflicts(text);
  assert.equal(conflicts.length, 3, "two outer conflicts and the nested one; the unclosed one is not a conflict");
  const [first, outer, inner] = conflicts;
  assert.equal(text.slice(first.ours.from, first.ours.to), "ours\n");
  assert.equal(text.slice(first.base!.from, first.base!.to), "base\n");
  assert.equal(text.slice(first.theirs.from, first.theirs.to), "theirs\n");
  assert.deepEqual([first.oursLabel, first.theirsLabel], ["HEAD", "feature"]);
  assert.equal(first.from, at("<<<<<<< HEAD"));
  assert.equal(first.to, at("middle"));
  // The nested conflict (longer markers) lies inside the outer one's « ours ».
  assert.equal(outer.base, null);
  assert.equal(text.slice(outer.theirs.from, outer.theirs.to), "outer theirs\n");
  assert.ok(inner.from >= outer.ours.from && inner.to <= outer.ours.to);
  assert.equal(text.slice(inner.ours.from, inner.ours.to), "inner ours\n");
  assert.equal(text.slice(inner.theirs.from, inner.theirs.to), "inner theirs\n");
  // « Garder la nôtre / la leur / les deux »
  const apply = (c: { from: number; to: number; insert: string }) => text.slice(0, c.from) + c.insert + text.slice(c.to);
  assert.ok(apply(resolveConflict(text, first, "ours")).startsWith("before\nours\nmiddle"));
  assert.ok(apply(resolveConflict(text, first, "theirs")).startsWith("before\ntheirs\nmiddle"));
  assert.ok(apply(resolveConflict(text, first, "both")).startsWith("before\nours\ntheirs\nmiddle"));
  // CRLF text: offsets stay right, the markers' line ending is dropped with them.
  const crlf = "<<<<<<< a\r\nx\r\n=======\r\ny\r\n>>>>>>> b\r\nz";
  const [c] = findConflicts(crlf);
  assert.equal(crlf.slice(c.ours.from, c.ours.to), "x\r\n");
  const r = resolveConflict(crlf, c, "theirs");
  assert.equal(crlf.slice(0, r.from) + r.insert + crlf.slice(r.to), "y\r\nz");
});
