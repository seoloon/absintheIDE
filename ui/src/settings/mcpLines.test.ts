import { test } from "node:test";
import assert from "node:assert/strict";
import { fromLines, toLines } from "./mcpLines.ts";

test("secret_lines_become_references_and_kept_ones_stay", () => {
  const old = { TOKEN: { secret: "mcp:user:fs:TOKEN" }, MODE: "fast" };
  assert.equal(toLines(old), ["TOKEN=(trousseau)", "MODE=fast"].join("\n"));
  const out = fromLines(["TOKEN=(trousseau)", "MODE=slow", "KEY=secret:hunter2", "bad line"].join("\n"), "user", "fs", old);
  assert.deepEqual(out.map, { TOKEN: { secret: "mcp:user:fs:TOKEN" }, MODE: "slow", KEY: { secret: "mcp:user:fs:KEY" } });
  assert.deepEqual(out.secrets, { "mcp:user:fs:KEY": "hunter2" }, "only a new secret is stored");
});
