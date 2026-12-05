import { test } from "node:test";
import assert from "node:assert/strict";
import { addEntries, EMPTY, MAX_BLOCKS, prependHistory, type Entry } from "./conversation.ts";

const message = (seq: number, role: "agent" | "thought" | "user", text: string): Entry =>
  ({ type: "event", seq, event: { kind: "message", data: { role, blocks: [{ type: "text", text }] } } });
const note = (seq: number, text: string): Entry => ({ type: "note", seq, text });

test("merges_chunks_and_caps_blocks", () => {
  // Chunks of one message share its journal number: one block, text appended; a thought is its own block.
  let c = addEntries(EMPTY, [message(1, "agent", "Bon"), message(1, "agent", "jour"), message(2, "thought", "Je relis."), message(3, "agent", "Fait.")]);
  assert.deepEqual(c.blocks.map((b) => [b.kind, "text" in b ? b.text : ""]), [["agent", "Bonjour"], ["thought", "Je relis."], ["agent", "Fait."]]);
  // The user's message (the IDE's own entry) and an entry seen already (history, then the same live event).
  c = addEntries(c, [{ type: "user", seq: 4, blocks: [{ type: "text", text: "Merci" }] }, note(3, "doublon")]);
  assert.deepEqual(c.blocks.map((b) => b.kind), ["agent", "thought", "agent", "user"]);
  assert.equal(c.lastSeq, 4);
  // Past MAX_BLOCKS the oldest go (the journal keeps them: `session_history` when scrolling up).
  const many = Array.from({ length: MAX_BLOCKS + 100 }, (_, i) => note(10 + i, `n${i}`));
  c = addEntries(c, many);
  assert.equal(c.blocks.length, MAX_BLOCKS);
  assert.equal(c.older, true);
  assert.equal(c.blocks[0].seq, 10 + 100);
  assert.equal(c.firstSeq, 10 + 100);
  // An older page goes before, and says whether there is more.
  const back = prependHistory(c, [note(108, "a"), note(109, "b")], 2);
  assert.deepEqual(back.blocks.slice(0, 2).map((b) => b.seq), [108, 109]);
  assert.equal(back.firstSeq, 108);
  assert.equal(back.older, true, "a full page: maybe more");
  assert.equal(prependHistory(c, [note(109, "b")], 2).older, false);
});

test("tool_update_replaces_by_id", () => {
  let c = addEntries(EMPTY, [
    { type: "event", seq: 1, event: { kind: "plan", data: [{ content: "Écrire", priority: "high", status: "in_progress" }] } },
    { type: "event", seq: 2, event: { kind: "toolCall", data: { toolCallId: "t1", title: "Création de src/lib.rs", kind: "edit", status: "in_progress", locations: [{ path: "src/lib.rs" }], content: [] } } },
    message(3, "agent", "En cours"),
  ]);
  c = addEntries(c, [
    { type: "event", seq: 4, event: { kind: "toolCallUpdate", data: { toolCallId: "t1", status: "completed", content: [{ type: "diff", path: "src/lib.rs", oldText: null, newText: "fn a() {}\n" }] } } },
    { type: "event", seq: 5, event: { kind: "plan", data: [{ content: "Écrire", priority: "high", status: "completed" }] } },
  ]);
  const tools = c.blocks.filter((b) => b.kind === "tool");
  assert.equal(tools.length, 1, "updated in place, not added");
  const t = tools[0];
  assert.ok(t.kind === "tool");
  assert.equal(t.status, "completed");
  assert.equal(t.title, "Création de src/lib.rs", "absent fields keep their value");
  assert.equal(t.toolKind, "edit");
  assert.deepEqual(t.locations, [{ path: "src/lib.rs" }]);
  assert.equal(t.content.length, 1);
  assert.equal(c.blocks.indexOf(t), 0, "stays where it was");
  assert.deepEqual(c.plan.map((p) => p.status), ["completed"], "the current plan");
  // An update whose call is no longer in memory (capped) is shown anyway.
  c = addEntries(c, [{ type: "event", seq: 6, event: { kind: "toolCallUpdate", data: { toolCallId: "t9", status: "failed" } } }]);
  const lost = c.blocks[c.blocks.length - 1];
  assert.ok(lost.kind === "tool" && lost.id === "t9" && lost.status === "failed");
});
