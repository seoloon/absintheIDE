// node --test scripts/release/*.test.mjs (also run by `pnpm test`)
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { addChangelogSection, changelogSection, channelJson, mismatches, newer, readVersions, setVersions } from "./lib.mjs";
import { jobs, refusals } from "./build.mjs";
import { createArgs } from "./upload.mjs";
import { channelFiles } from "./publish-channel.mjs";

/** A miniature repository: the files where the version lives. */
function fixture() {
  const root = mkdtempSync(join(tmpdir(), "absinthe-release-"));
  for (const d of ["crates/core", "crates/git"]) mkdirSync(join(root, d), { recursive: true });
  writeFileSync(join(root, "Cargo.toml"), '[workspace]\nmembers = ["crates/core"]\n\n[workspace.package]\nedition = "2024"\nversion = "0.1.0"\nlicense = "MIT"\n');
  writeFileSync(join(root, "crates/git/Cargo.toml"), '[package]\nversion.workspace = true\n[dependencies]\nabsinthe-core = { version = "0.1.0", path = "../core" }\nserde = { version = "1", features = [] }\n');
  return root;
}

test("bump updates every version field and nothing else", () => {
  const root = fixture();
  setVersions(root, "0.2.0-beta.1");
  assert.deepEqual(mismatches(root), []);
  assert.ok(Object.values(readVersions(root)).every((v) => v === "0.2.0-beta.1"));
  assert.match(readFileSync(join(root, "crates/git/Cargo.toml"), "utf8"), /serde = \{ version = "1"/, "foreign dependencies keep their requirement");
  assert.match(readFileSync(join(root, "Cargo.toml"), "utf8"), /edition = "2024"/);
});

test("check-versions detects a divergent file", () => {
  const root = fixture();
  writeFileSync(join(root, "crates/core/Cargo.toml"), '[dependencies]\nabsinthe-i18n = { version = "0.1.1", path = "../i18n" }\n');
  const bad = mismatches(root);
  assert.equal(bad.length, 1);
  assert.match(bad[0], /crates\/core\/Cargo\.toml/);
});

test("changelog: a section is added once and read back", () => {
  const root = fixture();
  addChangelogSection(root, "0.2.0", "2026-12-07");
  writeFileSync(join(root, "CHANGELOG.md"), readFileSync(join(root, "CHANGELOG.md"), "utf8").replace("- \n", "- Mises à jour automatiques\n"));
  addChangelogSection(root, "0.2.0", "2026-12-08");
  addChangelogSection(root, "0.3.0", "2026-12-09");
  assert.equal(changelogSection(root, "0.2.0"), "- Mises à jour automatiques");
  assert.equal(changelogSection(root, "0.3.0"), "-");
  assert.equal(changelogSection(root, "9.9.9"), "");
});

test("build refuses a dirty tree, a missing tag, a missing key and divergent versions", () => {
  const ok = { mismatched: [], dirty: false, tags: ["v0.2.0"], version: "0.2.0", env: { TAURI_SIGNING_PRIVATE_KEY: "k", TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "" } };
  assert.deepEqual(refusals(ok), []);
  assert.equal(refusals({ ...ok, dirty: true }).length, 1);
  assert.match(refusals({ ...ok, tags: ["v0.1.0"] })[0], /étiquette v0\.2\.0/);
  assert.match(refusals({ ...ok, env: {} }).join(), /TAURI_SIGNING_PRIVATE_KEY absente/);
  assert.equal(refusals({ ...ok, mismatched: ["x"] }).length, 1);
});

test("build: a release makes every package of its system, a local build this machine's alone", () => {
  assert.deepEqual(jobs("win32", "x64", true).map((j) => j.platform), ["windows-x86_64-nsis"]);
  assert.deepEqual(jobs("darwin", "arm64", true).map((j) => j.platform), ["darwin-aarch64", "darwin-x86_64"]);
  assert.deepEqual(jobs("darwin", "x64", false).map((j) => j.target), ["x86_64-apple-darwin"]);
  assert.deepEqual(jobs("linux", "x64", true), []);
});

// Without it, the hardened runtime kills the app as soon as a WASM plugin runs.
test("macOS: the app may execute the code wasmtime compiles", () => {
  const app = join(import.meta.dirname, "../../crates/app");
  const { bundle } = JSON.parse(readFileSync(join(app, "tauri.conf.json"), "utf8"));
  assert.match(readFileSync(join(app, bundle.macOS.entitlements), "utf8"), /allow-unsigned-executable-memory<\/key>\s*<true\/>/);
});

test("upload: a draft, a pre-release for a beta", () => {
  assert.ok(createArgs("0.2.0", "n").includes("--draft"));
  assert.ok(!createArgs("0.2.0", "n").includes("--prerelease"));
  assert.ok(createArgs("0.2.0-beta.1", "n").includes("--prerelease"));
});

test("channel json is built from the release's fragments", () => {
  const json = channelJson("0.2.0", "notes", [{ platform: "windows-x86_64-nsis", signature: "SIG", file: "Absinthe_0.2.0_x64-setup.exe" }], "2026-12-07T00:00:00Z");
  assert.deepEqual(json, {
    version: "0.2.0", notes: "notes", pub_date: "2026-12-07T00:00:00Z",
    platforms: { "windows-x86_64-nsis": { signature: "SIG", url: "https://github.com/seoloon/absintheIDE/releases/download/v0.2.0/Absinthe_0.2.0_x64-setup.exe" } },
  });
});

test("a stable release also feeds beta, unless beta already has a newer version", () => {
  const stable = { version: "0.2.0" };
  assert.deepEqual(Object.keys(channelFiles("stable", stable, null)), ["stable.json", "beta.json"]);
  assert.deepEqual(Object.keys(channelFiles("stable", stable, { version: "0.2.1-beta.1" })), ["stable.json"]);
  assert.deepEqual(Object.keys(channelFiles("stable", stable, { version: "0.2.0-beta.3" })), ["stable.json", "beta.json"]);
  assert.deepEqual(Object.keys(channelFiles("beta", { version: "0.3.0-beta.1" }, null)), ["beta.json"]);
});

test("semver precedence", () => {
  assert.ok(newer("0.2.0", "0.1.9"));
  assert.ok(newer("0.2.0", "0.2.0-beta.9"));
  assert.ok(!newer("0.2.0-beta.1", "0.2.0"));
  assert.ok(newer("0.2.0-beta.10", "0.2.0-beta.2"));
});

test("nextVersion: patch/minor/major reset the lower parts, an explicit version passes, junk is refused", async () => {
  const { nextVersion } = await import("./lib.mjs");
  assert.equal(nextVersion("0.1.3", "patch"), "0.1.4");
  assert.equal(nextVersion("0.1.3", "minor"), "0.2.0");
  assert.equal(nextVersion("0.1.3-beta.1", "major"), "1.0.0");
  assert.equal(nextVersion("0.1.0", "0.2.0-beta.1"), "0.2.0-beta.1");
  assert.equal(nextVersion("0.1.0", "x"), null);
});

test("publishing an older version moves no channel back", () => {
  const newest = { version: "0.4.0" };
  assert.deepEqual(Object.keys(channelFiles("stable", { version: "0.3.1" }, newest, newest)), []);
});
