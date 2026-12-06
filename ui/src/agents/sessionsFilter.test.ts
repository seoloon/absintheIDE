import { test } from "node:test";
import assert from "node:assert/strict";
import { countsOf, groupsOf, isWaiting, stateBadge, subtitleOf } from "./sessionsFilter.ts";
import type { SessionInfo } from "./agentsStore.ts";

const info = (over: Partial<SessionInfo> = {}): SessionInfo => ({
  id: "s1-0", workspace: 1, project: "D:\\p\\absinthe", agent: "claude-code", title: "Docking", state: { state: "ready" },
  copy: { root: "C:\\copies\\s1", kind: { type: "worktree", branch: "agent/docking", headOid: "abc" } },
  planProgress: null, pendingPermissions: [], filesToReview: 0, memoryBytes: 0, created: 0, lastActive: 0,
  pid: 42, agentSession: "sess-1", resumable: true, modes: null, ...over,
});
const permission = {
  request: 7, toolCall: { toolCallId: "t2", title: "Terminal", kind: "execute" as const, rawInput: { command: "cargo test" } },
  options: [], canAlways: true, allowOnce: true,
};
const name = (id: string) => ({ "claude-code": "Claude Code", codex: "Codex" })[id] ?? id;

test("counts_and_groups_by_project", () => {
  // jet-01 Agents: two sessions of this window's project, two of another, one of a third; « Toutes 5 · En attente 1 ·
  // Actives 2 » and the groups in that order (this project first, then by name).
  const here = "D:\\p\\absinthe";
  const all = [
    info({ id: "a", state: { state: "permission" }, pendingPermissions: [permission] }),
    info({ id: "b", agent: "codex", state: { state: "running", tool: null }, planProgress: [3, 5] }),
    info({ id: "c", project: "D:\\p\\sldr", agent: "codex", state: { state: "error", message: "build échoué" } }),
    info({ id: "d", project: "D:\\p\\core-website", state: { state: "running", tool: "Lecture" } }),
    info({ id: "e", project: "D:\\p\\core-website", state: { state: "finished" }, pid: null }),
  ];
  assert.deepEqual(countsOf(all, () => 0), { all: 5, waiting: 1, active: 2 });
  assert.deepEqual(groupsOf(all, "all", here, () => 0).map((g) => [g.name, g.sessions.map((s) => s.id)]), [
    ["absinthe", ["a", "b"]], ["core-website", ["d", "e"]], ["sldr", ["c"]],
  ]);
  assert.deepEqual(groupsOf(all, "active", here, () => 0).map((g) => [g.name, g.sessions.map((s) => s.id)]), [["absinthe", ["b"]], ["core-website", ["d"]]]);
  // Windows paths compare without case (the core gives canonical roots, a window may spell its own differently).
  assert.equal(groupsOf(all, "all", "d:\\P\\Absinthe", () => 0)[0].name, "absinthe");

  assert.deepEqual(all.map((s) => stateBadge(s)?.label ?? null), ["Permission", "En cours", "Erreur", "En cours", "Terminée"]);
  assert.equal(stateBadge(info({ state: { state: "interrupted", reason: "x" } }))?.label, "Interrompue");
  assert.equal(stateBadge(info()), null, "a ready session has no badge");

  const sub = (s: SessionInfo, files = 0) => subtitleOf(s, files, here, name);
  assert.equal(sub(all[0]), "Claude Code · cargo test en attente");
  assert.equal(sub(all[1]), "Codex · 3/5 étapes");
  assert.equal(sub(all[2]), "Codex · build échoué");
  assert.equal(sub(all[3]), "Claude Code · autre fenêtre");
  assert.equal(sub(info({ state: { state: "finished" } }), 4), "Claude Code · 4 fichiers à relire");
  assert.equal(sub(info(), 1), "Claude Code · 1 fichier à relire");
  assert.equal(sub(info({ state: { state: "running", tool: "Lecture de layout.rs" } })), "Claude Code · Lecture de layout.rs");
  assert.equal(sub(info()), "Claude Code · prête");
});

test("waiting_means_permission_or_review", () => {
  const files = (n: number) => () => n;
  assert.equal(isWaiting(info({ state: { state: "permission" }, pendingPermissions: [permission] }), 0), true);
  assert.equal(isWaiting(info(), 2), true, "proposals to review");
  assert.equal(isWaiting(info({ state: { state: "running", tool: null } }), 0), false);
  assert.equal(isWaiting(info({ state: { state: "finished" } }), 3), false, "a closed session has nothing left to review");
  assert.deepEqual(countsOf([info(), info({ id: "x", state: { state: "interrupted", reason: "r" } })], files(1)), { all: 2, waiting: 2, active: 0 });
  assert.deepEqual(groupsOf([info({ id: "r" }), info({ id: "q", state: { state: "starting" } })], "waiting", "D:\\p\\absinthe", (id) => (id === "r" ? 1 : 0))
    .flatMap((g) => g.sessions.map((s) => s.id)), ["r"]);
});
