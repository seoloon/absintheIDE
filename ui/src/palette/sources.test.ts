import { test } from "node:test";
import assert from "node:assert/strict";
import { limitOf, parseInput, rankCommands, rankProjects, rankScripts, splitCommand } from "./sources.ts";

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

test("weak_command_matches_are_left_out", () => {
  const items = [
    { title: "Fermer tous les onglets", category: "Onglets" },
    { title: "Routes Next.js", category: "Affichage" },
    { title: "Tests : relancer le dernier", category: "Tests" },
    { title: "Git : push", category: "Git" },
    { title: "Fermer le projet", category: "Projet" },
  ];
  // jet-01 palette, `test`: the test commands only, not letters scattered over other titles.
  assert.deepEqual(rankCommands("test", items).map((h) => h.item.title), ["Tests : relancer le dernier"]);
  assert.deepEqual(rankCommands("ferm", items).map((h) => h.item.title), ["Fermer tous les onglets", "Fermer le projet"]);
  assert.deepEqual(rankCommands("git push", items).map((h) => h.item.title), ["Git : push"]);
  assert.equal(rankCommands("f", items).length, 2, "one letter: from a word's start");
  assert.equal(rankCommands("", items).length, items.length, "no query: all");
});

test("recent_projects_match_their_name_first", () => {
  const items = [
    { name: "absinthe", path: "C:/Users/ana/AppData/Local/Temp/absinthe" },
    { name: "tests-e2e", path: "D:/dev/tests-e2e" },
    { name: "app", path: "D:/test/app" },
  ];
  // `test`: by name, then a path holding the word itself; `…/Temp/…` no longer matches.
  assert.deepEqual(rankProjects("test", items).map((h) => h.item.name), ["tests-e2e", "app"]);
  assert.deepEqual(rankProjects("abs", items).map((h) => h.item.name), ["absinthe"]);
});

test("equal_scripts_take_each_source_in_turn", () => {
  const item = (id: string, display: string, command: string, cwd: string, source: string) => ({ id, display, command, cwd, source });
  const items = [
    item("npm::test", "pnpm test", "pnpm run test", "", "packageJson"),
    item("npm:ui:test", "pnpm test · ui", "pnpm run test", "ui", "packageJson"),
    item("npm:x:test", "pnpm test · x", "pnpm run test", "x", "packageJson"),
    item("cargo:test:absinthe-core", "cargo test -p absinthe-core", "cargo test -p absinthe-core", "crates/core", "cargo"),
    item("cargo:test:absinthe-git", "cargo test -p absinthe-git", "cargo test -p absinthe-git", "crates/git", "cargo"),
  ];
  const ids = rankScripts("test", items).map((h) => h.item.id);
  assert.deepEqual(ids.slice(0, 3), ["cargo:test:absinthe-core", "npm::test", "cargo:test:absinthe-git"], "the project's task first, then each source in turn");
  assert.equal(ids.length, 5);
});

test("hash_prefix_selects_agents", () => {
  assert.deepEqual(parseInput("#fix it", "all"), { tab: "agents", query: "fix it", sources: ["agents"], line: null });
  assert.deepEqual(parseInput("x", "agents").sources, ["agents"]);
});
