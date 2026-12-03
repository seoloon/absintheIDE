import { test } from "node:test";
import assert from "node:assert/strict";
import { runnableCommand, runnableVerb, type Runnable } from "./runnables.ts";

// As rust-analyzer sends them (`experimental/runnables`).
const testFn: Runnable = {
  label: "test tests::parses_line",
  kind: "cargo",
  location: { targetRange: { start: { line: 10, character: 4 } } },
  args: { workspaceRoot: "D:\\p", cwd: "D:\\p\\crates\\lsp", cargoArgs: ["test", "--package", "absinthe-lsp", "--lib"], executableArgs: ["tests::parses_line", "--exact", "--show-output"] },
};

test("runnable_becomes_the_cargo_command_line", () => {
  assert.deepEqual(runnableCommand(testFn), {
    args: ["test", "--package", "absinthe-lsp", "--lib", "--", "tests::parses_line", "--exact", "--show-output"],
    cwd: "D:\\p\\crates\\lsp",
  });
  assert.equal(runnableVerb(testFn), "Tester");
  // `fn main`: no executable arguments, no `--`; older servers only give the workspace root.
  const main: Runnable = { label: "run app", kind: "cargo", args: { workspaceRoot: "D:\\p", cargoArgs: ["run", "--package", "app", "--bin", "app"], executableArgs: [] } };
  assert.deepEqual(runnableCommand(main), { args: ["run", "--package", "app", "--bin", "app"], cwd: "D:\\p" });
  assert.equal(runnableVerb(main), "Exécuter");
});
