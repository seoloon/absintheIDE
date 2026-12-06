import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanMessage } from "./commitMessage.pure.ts";

test("clean_message_strips_a_code_fence", () => {
  assert.equal(cleanMessage("```\nfix: a\n\nb\n```"), "fix: a\n\nb");
  assert.equal(cleanMessage("  fix: a  "), "fix: a");
});
