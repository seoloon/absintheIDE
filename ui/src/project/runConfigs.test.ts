import { test } from "node:test";
import assert from "node:assert/strict";
import type { ProjectProfile } from "../lib/core";
import { chips, resolveChoice, runItems, taskLabel } from "./runConfigs.ts";

const profile = (p: Partial<ProjectProfile>): ProjectProfile => ({
  technologies: [], packageManagers: [], scripts: [], cargo: null, services: [], recommendedTools: [], warnings: [], ...p,
});

const absinthe = profile({
  technologies: [
    { id: "rust", label: "Rust", version: "1.91" }, { id: "tauri", label: "Tauri", version: "2" },
    { id: "react", label: "React", version: null }, { id: "vite", label: "Vite", version: null }, { id: "tailwind", label: "Tailwind CSS", version: null },
  ],
  packageManagers: [{ kind: "cargo", dir: "", lockfile: "Cargo.lock" }, { kind: "pnpm", dir: "", lockfile: "pnpm-lock.yaml" }, { kind: "pnpm", dir: "x", lockfile: null }, { kind: "npm", dir: "servers", lockfile: "package-lock.json" }],
  scripts: [
    { id: "tauri::dev", label: "tauri dev", command: "pnpm exec tauri dev", cwd: "", source: "tauri" },
    { id: "npm::test", label: "pnpm test", command: "pnpm run test", cwd: "", source: "packageJson" },
    { id: "npm:ui:test", label: "pnpm test", command: "pnpm run test", cwd: "ui", source: "packageJson" },
  ],
});

test("chips_follow_the_mockup", () => {
  assert.deepEqual(chips(absinthe).map((c) => c.label), ["Rust 1.91", "Tauri 2", "React · Vite", "pnpm"]);
  assert.deepEqual(chips(profile({ technologies: [{ id: "vite", label: "Vite", version: null }] })).map((c) => c.label), ["Vite"], "Vite alone");
  assert.deepEqual(chips(null), []);
});

test("run_configs_first_and_same_labels_told_apart", () => {
  const items = runItems(absinthe, [{ name: "Serveur", command: "pnpm dev", cwd: "ui", debug: "Chrome" }, { name: "Serveur", command: "autre" }]);
  assert.deepEqual(items.map((i) => [i.id, i.display]), [
    ["run:Serveur", "Serveur"], ["tauri::dev", "tauri dev"], ["npm::test", "pnpm test"], ["npm:ui:test", "pnpm test · ui"],
  ]);
  assert.equal(items[0].debug, "Chrome");
});

test("choice_kept_while_it_exists", () => {
  const items = runItems(absinthe, []);
  assert.deepEqual(resolveChoice(null, items, ["app"]), { kind: "task", id: "tauri::dev" }, "the app first");
  assert.deepEqual(resolveChoice({ kind: "task", id: "npm:ui:test" }, items, []), { kind: "task", id: "npm:ui:test" });
  assert.deepEqual(resolveChoice({ kind: "task", id: "gone" }, items, []), { kind: "task", id: "tauri::dev" });
  assert.deepEqual(resolveChoice({ kind: "launch", name: "app" }, items, ["app"]), { kind: "launch", name: "app" });
  assert.deepEqual(resolveChoice(null, [], ["app"]), { kind: "launch", name: "app" });
  assert.equal(resolveChoice(null, [], []), null);
});

test("status_shows_the_port", () => {
  const items = runItems(absinthe, []);
  assert.equal(taskLabel({ task: "tauri::dev", term: 1, running: true, url: "http://localhost:1420/" }, items), "tauri dev · :1420");
  assert.equal(taskLabel({ task: "npm:ui:test", term: 2, running: true, url: null }, items), "pnpm test · ui");
  assert.equal(taskLabel({ task: "x", term: 3, running: true, url: "http://127.0.0.1:3000" }, items), "x · :3000");
});
