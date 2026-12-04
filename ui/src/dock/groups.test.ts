import { test } from "node:test";
import assert from "node:assert/strict";
import { groupLook } from "./groups.ts";

test("side_groups_show_their_heading_only_and_mixed_groups_show_tabs", () => {
  // jet-01: the explorer column (one or several side panels, switched by the activity bar), « Historique » alone.
  assert.deepEqual(groupLook(["files"]), { side: true, bottom: false });
  assert.deepEqual(groupLook(["files", "git", "search", "routes", "debug"]), { side: true, bottom: false });
  assert.deepEqual(groupLook(["history"]), { side: true, bottom: false });
  // A side panel dropped among editors (or « Historique » with the explorer): a normal tab, the group is the editors'.
  assert.deepEqual(groupLook(["editor", "files"]), { side: false, bottom: false });
  assert.deepEqual(groupLook(["files", "history"]), { side: false, bottom: false });
  assert.deepEqual(groupLook(["git", "terminal"]), { side: false, bottom: false });
  // Bottom panels keep their tabs; an empty group (being emptied by a drag) or an unknown panel shows its header.
  assert.deepEqual(groupLook(["terminal", "problems"]), { side: false, bottom: true });
  assert.deepEqual(groupLook([]), { side: false, bottom: false });
  assert.deepEqual(groupLook([undefined]), { side: false, bottom: false });
});
