import { test } from "node:test";
import assert from "node:assert/strict";
import { dependencyIn, dependencyKeyAt, level, newer, updatesOf, visibleSections, type DepSection, type Dependency } from "./depsStore.ts";

const dep = (name: string, resolved: string | null, latest: string | null, compatible: string | null, issues = 0): Dependency => ({
  name, manager: "pnpm", dir: "ui", kind: "normal", requirement: "^1", resolved, latest, latestCompatible: compatible,
  issues: Array.from({ length: issues }, (_, i) => ({ severity: "high", id: `GHSA-${i}`, title: "t", url: null })),
  rename: null, inherited: false, target: null, registry: true,
});
const section = (deps: Dependency[], extra: Partial<DepSection> = {}): DepSection => ({
  manager: "pnpm", dir: "ui", manifest: "ui/package.json", lockfile: "pnpm-lock.yaml", deps, error: null, note: null, missing: null, ...extra,
});

test("filters_updates_and_issues", () => {
  const react = dep("react", "19.0.0", "19.2.0", "19.2.0");
  const vite = dep("vite", "6.1.0", "7.0.0", "6.3.5", 2);
  const zod = dep("zod", "3.24.0", "3.24.0", "3.24.0");
  const unchecked = dep("left-pad", "1.1.0", null, null);
  const sections = [section([react, vite, zod, unchecked]), section([], { manager: "cargo", dir: "", manifest: "Cargo.toml", error: "cargo metadata : …" })];
  const names = (s: DepSection[]) => s.map((x) => [x.manager, x.deps.map((d) => d.name)]);

  assert.deepEqual(names(visibleSections(sections, "all", "")), [["pnpm", ["react", "vite", "zod", "left-pad"]], ["cargo", []]]);
  assert.deepEqual(names(visibleSections(sections, "updates", "")), [["pnpm", ["react", "vite"]], ["cargo", []]], "the section with an error stays");
  assert.deepEqual(names(visibleSections(sections, "issues", "")), [["pnpm", ["vite"]], ["cargo", []]]);
  assert.deepEqual(names(visibleSections(sections, "all", "VI")), [["pnpm", ["vite"]], ["cargo", []]], "search ignores case");
  assert.deepEqual(names(visibleSections([section([zod])], "updates", "")), [], "nothing to update: the section goes");

  // The two updates of a row: within the requirement, and the latest when it is another one.
  assert.deepEqual(updatesOf(vite), { compatible: "6.3.5", latest: "7.0.0" });
  assert.deepEqual(updatesOf(react), { compatible: "19.2.0", latest: null });
  assert.deepEqual(updatesOf(zod), { compatible: null, latest: null });
  assert.deepEqual(updatesOf(dep("x", null, "2.0.0", "2.0.0")), { compatible: null, latest: null }, "not installed: no update");
  assert.equal(newer("1.10.0", "1.9.9"), true);
  assert.equal(newer("1.0.0", "1.0.0"), false);
  // The badge's colour.
  assert.equal(level("6.1.0", "7.0.0"), "major");
  assert.equal(level("0.11.0", "0.12.1"), "major", "0.x: a minor breaks");
  assert.equal(level("6.1.0", "6.3.5"), "minor");
  assert.equal(level("6.1.0", "6.1.4"), "patch");
});

test("dependency_under_the_cursor", () => {
  const pkg = '{\n  "name": "ui",\n  "scripts": {\n    "dev": "vite"\n  },\n  "dependencies": {\n    "react": "^19.0.0",\n    "@types/node": "^22"\n  },\n  "devDependencies": { "vite": "^6.1.0" }\n}\n';
  const at = (s: string) => pkg.indexOf(s) + 2;
  assert.equal(dependencyKeyAt("package.json", pkg, at('"react"')), "react");
  assert.equal(dependencyKeyAt("package.json", pkg, at('"@types/node"')), "@types/node");
  assert.equal(dependencyKeyAt("package.json", pkg, at('"dev"')), null, "a script");
  assert.equal(dependencyKeyAt("package.json", pkg, at('"name"')), null);

  const toml = '[package]\nname = "app"\n\n[dependencies]\nserde = { workspace = true }\njson = { package = "serde_json", version = "1.0" }\n\n[target.\'cfg(windows)\'.dev-dependencies]\nwinapi = "0.3"\n\n[dependencies.tokio]\nversion = "1"\n\n[features]\ndefault = []\n';
  const on = (s: string) => toml.indexOf(s) + 1;
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on("serde =")), "serde");
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on("json =")), "json", "the manifest's key (renamed)");
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on("winapi")), "winapi");
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on('version = "1"')), "tokio");
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on("default")), null);
  assert.equal(dependencyKeyAt("Cargo.toml", toml, on("name =")), null);

  const json = { ...dep("serde_json", "1.0.140", "1.0.150", "1.0.150"), manager: "cargo" as const, dir: "app", rename: "json" };
  const sections = [section([dep("react", "19.0.0", null, null)]), section([json], { manager: "cargo", dir: "app" })];
  assert.equal(dependencyIn(sections, "app/Cargo.toml", "json"), json);
  assert.equal(dependencyIn(sections, "ui/package.json", "react")?.name, "react");
  assert.equal(dependencyIn(sections, "package.json", "react"), undefined, "another folder");
});
