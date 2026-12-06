import { test } from "node:test";
import assert from "node:assert/strict";
import { contextText } from "./contextText.ts";

const s = { title: "Refonte" } as never;

test("context_keeps_the_last_messages_and_the_files", () => {
  const blocks = [{ kind: "user", text: "fais A" }, { kind: "tool" }, { kind: "agent", text: "A fait" }];
  const t = contextText(s, blocks, ["src/a.rs"]);
  assert.match(t, /Moi : fais A/);
  assert.match(t, /Toi : A fait/);
  assert.match(t, /src\/a\.rs/);
  assert.ok(!t.includes("tool"));
});

test("context_is_capped", () => {
  const blocks = Array.from({ length: 40 }, (_, i) => ({ kind: "agent", text: `${i}`.repeat(1400) }));
  assert.ok(contextText(s, blocks, []).length < 9500);
});
