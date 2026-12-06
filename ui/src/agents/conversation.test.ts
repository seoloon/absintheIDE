import { test } from "node:test";
import assert from "node:assert/strict";
import { addEntries, blockKey, commandOf, EMPTY, MAX_BLOCKS, prependHistory, shownCommand, type Entry } from "./conversation.ts";

const message = (seq: number, role: "agent" | "thought" | "user", text: string): Entry =>
  ({ type: "event", seq, event: { kind: "message", data: { role, blocks: [{ type: "text", text }] } } });
const note = (seq: number, text: string): Entry => ({ type: "note", seq, text });

test("merges_chunks_and_caps_blocks", () => {
  // Chunks of one message share its journal number: one block, text appended; a thought is its own block.
  let c = addEntries(EMPTY, [message(1, "agent", "Bon"), message(1, "agent", "jour"), message(2, "thought", "Je relis."), message(3, "agent", "Fait.")]);
  assert.deepEqual(c.blocks.map((b) => [b.kind, "text" in b ? b.text : ""]), [["agent", "Bonjour"], ["thought", "Je relis."], ["agent", "Fait."]]);
  // The user's message (the IDE's own entry) and an entry seen already (history, then the same live event).
  c = addEntries(c, [{ type: "user", seq: 4, blocks: [{ type: "text", text: "Merci" }, { type: "text", text: "> la sélection" }] }, note(3, "doublon")]);
  // The user's text and a selection chip are two blocks of one prompt: shown as two paragraphs, not glued.
  assert.equal((c.blocks[3] as { text: string }).text, "Merci" + String.fromCharCode(10, 10) + "> la sélection");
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

const tool = (seq: number, kind: "toolCall" | "toolCallUpdate", data: object): Entry => ({ type: "event", seq, event: { kind, data } });

test("older_page_completes_a_cut_tool_call", () => {
  // The newest page starts after the call: its update alone is an orphan block until the older page brings the call.
  const c = addEntries(EMPTY, [tool(10, "toolCallUpdate", { toolCallId: "t1", status: "completed" }), message(11, "agent", "Fait.")]);
  const back = prependHistory(c, [tool(9, "toolCall", { toolCallId: "t1", title: "cargo test", kind: "execute", status: "in_progress", rawInput: { command: "cargo test" } })], 200);
  assert.deepEqual(back.blocks.map((b) => blockKey(b)), ["tool:t1", "agent:11"]);
  const t = back.blocks[0] as Extract<typeof back.blocks[0], { kind: "tool" }>;
  assert.deepEqual([t.seq, t.title, t.toolKind, t.status, commandOf(t.rawInput)], [9, "cargo test", "execute", "completed", "cargo test"]);
});

test("command_shown_like_the_core_reads_it", () => {
  // As `rules::command_text`: a line, or `[shell, -c|-lc, line]`; any other list is not read (its quoting is lost).
  assert.equal(commandOf({ command: "ls -la" }), "ls -la");
  assert.equal(commandOf({ command: ["bash", "-lc", "cargo test && ls"] }), "cargo test && ls");
  assert.equal(commandOf({ command: ["sh", "-c", "echo"] }), "echo");
  assert.equal(commandOf({ command: ["rm", "-rf", "a b"] }), null);
  // Not read: the card still shows what will run, and says so.
  assert.deepEqual(shownCommand({ command: ["rm", "-rf", "a b"] }, "rm"), { text: 'rm\n["rm","-rf","a b"]', read: false });
  assert.deepEqual(shownCommand(undefined, "Lancer les tests"), { text: "Lancer les tests", read: false });
  assert.deepEqual(shownCommand({ command: "ls" }, "Lister"), { text: "ls", read: true });
});
