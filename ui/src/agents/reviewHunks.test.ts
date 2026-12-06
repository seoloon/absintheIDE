import { test } from "node:test";
import assert from "node:assert/strict";
import { hunkAt, type Hunk } from "./reviewHunks.ts";

const h = (id: string, start: number, end: number, conflict = false): Hunk => ({ id, baseRange: { start, end }, userRange: { start, end }, userText: "", agentText: "", conflict });

test("hunk_at_matches_exact_lines_then_touching", () => {
  const hunks = [h("a", 2, 4), h("b", 10, 10), h("c", 12, 14, true)];
  assert.equal(hunkAt(hunks, 2, 4)?.id, "a");
  assert.equal(hunkAt(hunks, 10, 10)?.id, "b", "an insertion has an empty range");
  assert.equal(hunkAt(hunks, 13, 15)?.id, "c", "overlapping when the ends differ");
  assert.equal(hunkAt(hunks, 6, 8), undefined);
});
