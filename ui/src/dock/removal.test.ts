import { test } from "node:test";
import assert from "node:assert/strict";
import { closeIfGone } from "./removal.ts";

const tick = () => new Promise((r) => setTimeout(r, 0));

test("a_reset_puts_panels_back_and_closes_none_in_the_core", async () => {
  // As `resetLayout`: every panel removed, then the same ones added again in the same task.
  const dock = new Set(["term", "git", "editor"]);
  const closed: string[] = [];
  for (const id of [...dock]) {
    dock.delete(id);
    closeIfGone(id, (x) => dock.has(x), (x) => closed.push(x));
  }
  for (const id of ["term", "git", "editor"]) dock.add(id);
  await tick();
  assert.deepEqual(closed, []);
});

test("a_panel_the_user_closed_is_closed_in_the_core", async () => {
  const dock = new Set(["term", "git"]);
  const closed: string[] = [];
  dock.delete("term");
  closeIfGone("term", (x) => dock.has(x), (x) => closed.push(x));
  await tick();
  assert.deepEqual(closed, ["term"]);
});
