import { test } from "node:test";
import assert from "node:assert/strict";
import { groupLook, placeOf, reopenAt } from "./groups.ts";

test("side_groups_show_their_heading_only_and_mixed_groups_show_tabs", () => {
  const look = (side: boolean, bottom = false, historyOnly = false) => ({ side, bottom, historyOnly });
  // jet-01: the explorer column (one or several side panels, switched by the activity bar), « Historique » alone.
  assert.deepEqual(groupLook(["files"]), look(true));
  assert.deepEqual(groupLook(["files", "git", "search", "routes", "debug"]), look(true));
  assert.deepEqual(groupLook(["history"]), look(true, false, true));
  assert.deepEqual(groupLook(["agentConversation"]), look(true, false, true), "« Agents » alone: its session tabs are its heading");
  assert.deepEqual(groupLook(["history", "agentConversation"]), look(false));
  // A side panel dropped among editors (or « Historique » with the explorer): a normal tab, the group is the editors'.
  assert.deepEqual(groupLook(["editor", "files"]), look(false));
  assert.deepEqual(groupLook(["files", "history"]), look(false));
  assert.deepEqual(groupLook(["git", "terminal"]), look(false));
  // Bottom panels keep their tabs; an empty group (being emptied by a drag) or an unknown panel shows its header.
  assert.deepEqual(groupLook(["terminal", "problems"]), look(false, true));
  assert.deepEqual(groupLook([]), look(false));
  assert.deepEqual(groupLook([undefined]), look(false));
});

// The dock of a 1280 px window: side column, editors over the terminals, « Historique » on the right.
const dock = { x: 68, y: 58, w: 1200, h: 630 };
const side = { id: "side", rect: { x: 68, y: 58, w: 253, h: 630 } };
const editors = { id: "ed", rect: { x: 325, y: 58, w: 581, h: 380 } };
const terms = { id: "term", rect: { x: 325, y: 442, w: 581, h: 246 } };
const history = { id: "hist", rect: { x: 911, y: 58, w: 357, h: 630 } };

test("a_side_panel_remembers_its_group_its_window_edge_or_its_neighbour", () => {
  // Sharing a group (the side column, or among the editors): back into that group.
  assert.deepEqual(placeOf({ ...editors, panels: 4 }, dock, [side, terms, history]), { groupId: "ed", position: "center" });
  // Alone in a full-height column at the window's left (or right) edge: that edge of the whole window.
  assert.deepEqual(placeOf({ ...side, panels: 1 }, dock, [editors, terms, history]), { groupId: null, position: "left" });
  assert.deepEqual(placeOf({ ...history, panels: 1 }, dock, [side, editors, terms]), { groupId: null, position: "right" });
  // Alone in a split right of the editors (above the terminals): right of the neighbour it shares the longest edge with.
  const split = { id: "split", rect: { x: 684, y: 58, w: 222, h: 378 } };
  const narrowEditors = { id: "ed", rect: { x: 325, y: 58, w: 355, h: 378 } };
  assert.deepEqual(placeOf({ ...split, panels: 1 }, dock, [side, narrowEditors, terms, history]), { groupId: "ed", position: "right" });
  // Alone below the editors: below them.
  const below = { id: "below", rect: { x: 325, y: 442, w: 581, h: 246 } };
  assert.deepEqual(placeOf({ ...below, panels: 1 }, dock, [side, editors, history]), { groupId: "ed", position: "bottom" });
  // The only group of the window: nothing to remember beside.
  assert.equal(placeOf({ id: "only", rect: dock, panels: 1 }, dock, []), undefined);
});

test("the_activity_bar_reopens_a_side_panel_where_it_was_else_in_the_side_column_never_among_editors", () => {
  const groups = [
    { id: "side", kinds: ["git"] },
    { id: "ed", kinds: ["editor", "files"] }, // the explorer was dropped among the editors
    { id: "hist", kinds: ["history"] },
  ];
  // Where the user last had it, while that group exists (or a window edge, always there).
  assert.deepEqual(reopenAt("search", { groupId: "ed", position: "right" }, groups), { groupId: "ed", position: "right" });
  assert.deepEqual(reopenAt("search", { groupId: null, position: "left" }, groups), { groupId: null, position: "left" });
  // Its group is gone, or it was never placed: the side-only column, not the editors' group (which holds a side panel)
  // nor « Historique »'s column.
  assert.deepEqual(reopenAt("search", { groupId: "gone", position: "center" }, groups), { groupId: "side", position: "center" });
  assert.deepEqual(reopenAt("routes", undefined, [groups[1], groups[2], groups[0]]), { groupId: "side", position: "center" });
  // No side column left: the default left column (whole window), for side panels only.
  assert.deepEqual(reopenAt("files", undefined, groups.slice(1)), { groupId: null, position: "left" });
  assert.equal(reopenAt("history", undefined, groups.slice(1)), null);
  assert.deepEqual(reopenAt("history", { groupId: "ed", position: "bottom" }, groups), { groupId: "ed", position: "bottom" });
});
