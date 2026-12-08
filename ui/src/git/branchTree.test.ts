import { test } from "node:test";
import assert from "node:assert/strict";
import { branchTree } from "./branchTree.ts";

test("branches_are_grouped_by_their_slashes", () => {
  const names = ["main", "feat/a", "fix/x", "feat/b", "feat/ui/c"].map((name) => ({ name }));
  const shape = (entries: ReturnType<typeof branchTree>): unknown[] => entries.map((e) => (e.type === "submenu" ? [e.label, shape(e.items)] : "label" in e ? e.label : null));
  const tree = branchTree(names, "l", (b, label) => ({ type: "item", key: b.name, label, onSelect: () => {} }));
  assert.deepEqual(shape(tree), ["main", ["feat/", ["a", "b", ["ui/", ["c"]]]], ["fix/", ["x"]]]);
});
