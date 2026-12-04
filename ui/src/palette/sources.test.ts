import { test } from "node:test";
import assert from "node:assert/strict";
import { limitOf, parseInput, rankScripts, splitCommand } from "./sources.ts";

test("prefixes_select_sources", () => {
  assert.deepEqual(parseInput("test", "all"), { tab: "all", query: "test", sources: ["scripts", "commands", "files", "projects"], line: null });
  assert.deepEqual(parseInput("main", "files"), { tab: "files", query: "main", sources: ["files"], line: null });
  // A prefix wins over the tab chosen.
  assert.deepEqual(parseInput(">git ", "files"), { tab: "commands", query: "git", sources: ["commands"], line: null });
  assert.deepEqual(parseInput("@Mux", "all"), { tab: "symbols", query: "Mux", sources: ["symbols"], line: null });
  assert.deepEqual(parseInput(":120", "all"), { tab: "all", query: "", sources: ["line"], line: 120 });
  assert.deepEqual(parseInput(":", "files"), { tab: "files", query: "", sources: ["line"], line: null }, "the line still to type");
  assert.deepEqual(parseInput(":12a", "all").line, null);
  assert.deepEqual(parseInput("", "symbols").sources, ["symbols"]);
  assert.deepEqual(parseInput("x", "projects").sources, ["projects"]);
  // « Tout » shows a few of each; a tab of its own, many.
  assert.ok(limitOf("files", "all") < limitOf("files", "files"));
});

test("scripts_rank_on_their_command_and_name", () => {
  const items = [
    { id: "a", label: "dev", display: "dev", command: "pnpm dev", cwd: "ui" },
    { id: "b", label: "test", display: "test", command: "cargo test -p absinthe-core", cwd: "crates/core" },
    { id: "c", label: "bench", display: "bench layout", command: "cargo bench layout", cwd: "" },
  ];
  assert.deepEqual(rankScripts("test", items).map((h) => h.item.id), ["b"]);
  assert.deepEqual(rankScripts("", items).map((h) => h.item.id), ["a", "b", "c"], "no query: all, in their order");
  assert.deepEqual(splitCommand("cargo test -p absinthe-core"), ["cargo test", "-p absinthe-core"], "its arguments greyed (jet-01)");
  assert.deepEqual(splitCommand("pnpm test"), ["pnpm test", ""]);
});
