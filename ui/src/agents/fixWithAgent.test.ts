import { test } from "node:test";
import assert from "node:assert/strict";
import { buildFixPrompt, targetSession, MAX_PROBLEMS } from "./fixWithAgent.ts";
import type { SessionInfo } from "./agentsStore.ts";

const diag = (line: number, path = "D:/p/src/a.rs") => ({ path, diagnostic: { range: { start: { line, character: 4 }, end: { line, character: 6 } }, severity: 1, code: "E0308", source: "rustc", message: "mismatched types" } });
const text = (b: { text?: string }[]) => b[0].text!;
const file = Array.from({ length: 100 }, (_, i) => `line ${i + 1}`);

test("prompt_uses_diagnostic_text_and_numbered_context", () => {
  const t = text(buildFixPrompt([diag(49)], "D:/p", () => file));
  assert.match(t, /src\/a\.rs:50:5: erreur\[E0308\] \(rustc\) mismatched types/);
  assert.match(t, /  40  line 40/);
  assert.match(t, /  60  line 60/);
  assert.doesNotMatch(t, /line 61\b/);
});

test("overlapping_contexts_are_merged_and_capped", () => {
  const t = text(buildFixPrompt([diag(20), diag(25)], "D:/p", () => file));
  assert.equal((t.match(/line 21\b/g) ?? []).length, 1, "one window for two close problems");
  const many = Array.from({ length: MAX_PROBLEMS + 5 }, (_, i) => diag(i % 100));
  assert.match(text(buildFixPrompt(many, "D:/p", () => file)), /… et 5 autres/);
});

test("targets_ready_session_else_new", () => {
  const s = (id: string, state: string, project = "D:/p") => ({ id, project, state: { state } }) as unknown as SessionInfo;
  assert.equal(targetSession([s("a", "running"), s("b", "ready")], "D:/p")?.id, "b");
  assert.equal(targetSession([s("a", "running")], "D:/p"), undefined);
  assert.equal(targetSession([s("a", "ready", "D:/q")], "D:/p"), undefined);
});
