import { test } from "node:test";
import assert from "node:assert/strict";
import { changeLetter, groups, splitPath } from "./gitStore.ts";
import type { GitEntry } from "./gitStore.ts";

const e = (path: string, index: GitEntry["index"], worktree: GitEntry["worktree"], conflict: GitEntry["conflict"] = null): GitEntry =>
  ({ path, origPath: null, index, worktree, conflict, submodule: false });

test("groups_staged_unstaged_untracked_and_conflicts", () => {
  const entries = [
    e("src/b.rs", "modified", "none"),
    e("src/a.rs", "added", "modified"), // staged and changed again: in both lists
    e("ui/Dock.tsx", "none", "modified"),
    e("README.md", "none", "deleted"),
    e("notes.txt", "none", "untracked"),
    e("src/c.rs", "modified", "modified", "bothModified"), // a conflict is only a conflict
  ];
  const g = groups(entries);
  assert.deepEqual(g.conflicts.map((x) => x.path), ["src/c.rs"]);
  assert.deepEqual(g.staged.map((x) => x.path), ["src/a.rs", "src/b.rs"], "sorted by path");
  assert.deepEqual(g.unstaged.map((x) => x.path), ["README.md", "src/a.rs", "ui/Dock.tsx"]);
  assert.deepEqual(g.untracked.map((x) => x.path), ["notes.txt"]);
  // The letter of each list's side: index for « Indexés », work tree for the others.
  assert.equal(changeLetter(g.staged[0].index), "A");
  assert.equal(changeLetter(g.unstaged[0].worktree), "D");
  assert.equal(changeLetter(g.untracked[0].worktree), "U");
  assert.deepEqual(splitPath("crates/core/src/lib.rs"), ["lib.rs", "crates/core/src"]);
  assert.deepEqual(splitPath("README.md"), ["README.md", ""]);
});
