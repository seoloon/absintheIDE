import { test } from "node:test";
import assert from "node:assert/strict";
import { badgeCount, emptyState, historyLoaded, idsOf, pendingPermissions, reduce, requestCompose, shownChanged, takeCompose, type SessionInfo } from "./agentsStore.ts";

const info = (over: Partial<SessionInfo> = {}): SessionInfo => ({
  id: "s1-0", workspace: 1, project: "D:\\p", agent: "fake", title: "Docking", state: { state: "ready" },
  copy: { root: "C:\\copies\\s1", kind: { type: "worktree", branch: "agent/docking", headOid: "abc" } },
  planProgress: null, pendingPermissions: [], filesToReview: 0, memoryBytes: 0, created: 0, lastActive: 0,
  pid: 42, agentSession: "sess-1", resumable: true, modes: null, ...over,
});
const permission = {
  request: 7, toolCall: { toolCallId: "t2", title: "cargo test", kind: "execute", rawInput: { command: "cargo test" } },
  options: [{ optionId: "ok", name: "Autoriser", kind: "allow_once" }], canAlways: true, allowOnce: true,
};

test("pending_permission_shown_in_every_window_of_project", () => {
  // Two windows of project D:\p (the session was started in the first), one of D:\q (its workspace id may be the
  // session's, reused from an earlier run): the core sends every window the same events, each keeps its project's.
  let [w1, w2, other] = [emptyState("D:\\p"), emptyState("D:\\p"), emptyState("D:\\q")];
  const asking = { type: "agentSessionState" as const, info: info({ state: { state: "permission" }, pendingPermissions: [permission] }) };
  [w1, w2, other] = [w1, w2, other].map((s) => reduce(s, asking));
  for (const w of [w1, w2]) {
    assert.deepEqual(pendingPermissions(w).map((p) => [p.session.id, p.permission.request]), [["s1-0", 7]]);
    assert.equal(badgeCount(w), 1);
  }
  assert.deepEqual(pendingPermissions(other), []);
  assert.equal(other.sessions.length, 0);
  // Answered from the second window: the core's next state clears the card everywhere.
  const answered = { type: "agentSessionState" as const, info: info({ state: { state: "running", tool: "cargo test" } }) };
  [w1, w2] = [w1, w2].map((s) => reduce(s, answered));
  assert.deepEqual(pendingPermissions(w1), []);
  assert.deepEqual(pendingPermissions(w2), []);
  // Files to review count in the badge too (`agentChanges` is the live count).
  w1 = reduce(w1, { type: "agentChanges", session: "s1-0", files: [{ path: "a.rs", status: "modified", added: 1, removed: 0, conflicts: 0 }] });
  assert.equal(badgeCount(w1), 1);
});

test("entries_before_history_wait_for_it", () => {
  // A session listed at startup: its live entries wait until its history is read, then those after it are added.
  let s = emptyState("D:\\p", ["s1-0"]);
  s = reduce(s, { type: "agentSessionState", info: info() });
  const note = (seq: number, text: string) => ({ type: "note", seq, text });
  s = reduce(s, { type: "agentSession", session: "s1-0", events: [note(3, "c"), note(4, "d")] });
  assert.equal(s.conversations["s1-0"], undefined);
  s = historyLoaded(s, "s1-0", [note(1, "a"), note(2, "b"), note(3, "c")]);
  assert.deepEqual(s.conversations["s1-0"].blocks.map((b) => b.seq), [1, 2, 3, 4]);
  // A session started after the window: its conversation is the live entries, even those before its first state.
  s = reduce(s, { type: "agentSession", session: "s2-0", events: [note(0, "x")] });
  s = reduce(s, { type: "agentSessionState", info: info({ id: "s2-0" }) });
  assert.deepEqual(s.conversations["s2-0"].blocks.map((b) => b.seq), [0]);
});

test("other_projects_entries_render_nothing", () => {
  // Every window gets every session's entries: those it only keeps waiting (another project's session) must not
  // re-render its panel (review I2), while its own sessions' entries do.
  let s = emptyState("D:\\p", []);
  s = reduce(s, { type: "agentSessionState", info: info() });
  const note = (seq: number) => ({ type: "note", seq, text: "n" });
  const other = reduce(s, { type: "agentSession", session: "ailleurs-0", events: [note(1)] });
  assert.notEqual(other, s);
  assert.equal(shownChanged(s, other), false);
  assert.equal(shownChanged(s, reduce(s, { type: "agentSession", session: "s1-0", events: [note(1)] })), true);
});

test("compose_request_taken_once", () => {
  // « Demander à l’agent » with the panel closed: the request waits for the composer that mounts, then is gone.
  requestCompose([{ kind: "file", path: "D:\\p\\a.rs" }]);
  assert.deepEqual(takeCompose()?.chips, [{ kind: "file", path: "D:\\p\\a.rs" }]);
  assert.equal(takeCompose(), null);
});

test("accept_skips_conflicts_reject_takes_them", () => {
  const hunk = (id: string, conflict: boolean) => ({ id, baseRange: { start: 0, end: 1 }, userRange: { start: 0, end: 1 }, userText: "a", agentText: "b", conflict });
  const text = { proposal: { kind: "text" as const, path: "a.rs", hunks: [hunk("h1", false), hunk("h2", true)] }, base: "", agent: "", user: "" };
  assert.deepEqual(idsOf(text, false), ["h1"], "a conflict is never accepted as is");
  assert.deepEqual(idsOf(text, true), ["h1", "h2"]);
  const binary = { proposal: { kind: "binary" as const, path: "a.png", before: 1, after: 2, conflict: true, id: "b1" }, base: null, agent: null, user: null };
  assert.deepEqual([idsOf(binary, false), idsOf(binary, true)], [[], ["b1"]]);
  assert.deepEqual(idsOf({ proposal: null, base: null, agent: null, user: null }, true), []);
});

test("history_read_mid_message_keeps_every_chunk", () => {
  // A window shows the panel while the agent streams (review N1): the history holds the growing message with the
  // chunks merged so far (`parts`); live chunks carry their index (`part`) in that line. Those not in the history are
  // kept, those in it are not shown twice.
  const chunk = (part: number, text: string) => ({ type: "event", seq: 5, part, event: { kind: "message", data: { role: "agent", blocks: [{ type: "text", text }] } } });
  let s = emptyState("D:\\p", ["s1-0"]);
  s = reduce(s, { type: "agentSessionState", info: info() });
  s = reduce(s, { type: "agentSession", session: "s1-0", events: [chunk(0, "Je ")] }); // in the core's snapshot
  s = reduce(s, { type: "agentSession", session: "s1-0", events: [chunk(1, "regarde ")] }); // after it, before the reply
  s = historyLoaded(s, "s1-0", [{ ...chunk(0, "Je "), parts: 1 } as never]);
  s = reduce(s, { type: "agentSession", session: "s1-0", events: [chunk(2, "le fichier.")] });
  assert.deepEqual(s.conversations["s1-0"].blocks.map((b) => (b as { text: string }).text), ["Je regarde le fichier."]);
});

test("dashboard_list_holds_every_projects_sessions", () => {
  let s = emptyState("D:\\p");
  s = reduce(s, { type: "agentSessionState", info: info({ id: "a" }) });
  s = reduce(s, { type: "agentSessionState", info: info({ id: "b", project: "D:\\q" }) });
  s = reduce(s, { type: "agentSessionState", info: info({ id: "b", project: "D:\\q", title: "Renommée" }) });
  assert.deepEqual(s.all.map((x) => [x.id, x.title]), [["a", "Docking"], ["b", "Renommée"]]);
  assert.deepEqual(s.sessions.map((x) => x.id), ["a"], "the window's own list stays its project's");
});
