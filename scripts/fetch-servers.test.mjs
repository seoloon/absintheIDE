// node --test scripts/fetch-servers.test.mjs (also run by `pnpm test`)
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { agentModules, htmlScriptLibs, install, installNpm, installNpmModule, latestAsset, offlineSchema, parseManifest, PLATFORMS } from "./fetch-servers.mjs";

const quiet = () => {};

/** Serves `body` on a local port for the time of `fn(url)`. */
async function serving(body, fn) {
  const server = createServer((_, res) => res.end(body));
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  try {
    return await fn(`http://127.0.0.1:${server.address().port}/taplo-darwin-aarch64.gz`);
  } finally {
    server.close();
  }
}

test("a wrong SHA-256 fails and installs nothing", async () => {
  const dir = mkdtempSync(join(tmpdir(), "absinthe-fetch-"));
  const body = gzipSync("binaire");
  await serving(body, async (url) => {
    await assert.rejects(install({ url, sha256: "0".repeat(64) }, join(dir, "taplo"), "taplo", "0.10.0", { log: quiet }), /SHA-256/);
    assert.deepEqual(readdirSync(dir), [], "nothing written, not even a partial folder");
    await assert.rejects(install({ url }, join(dir, "taplo"), "taplo", "0.10.0", { log: quiet }), /aucune SHA-256/, "the build requires one");
    assert.deepEqual(readdirSync(dir), []);

    const sha256 = createHash("sha256").update(body).digest("hex");
    await install({ url, sha256 }, join(dir, "taplo"), "taplo", "0.10.0", { log: quiet });
    const exe = process.platform === "win32" ? "taplo.exe" : "taplo";
    assert.equal(readFileSync(join(dir, "taplo", exe), "utf8"), "binaire");
    assert.equal(readFileSync(join(dir, "taplo", "version"), "utf8"), "0.10.0");
    assert.deepEqual(readdirSync(dir), ["taplo"]);
  });
});

test("the manifest pins every program for every platform", () => {
  const manifest = parseManifest(readFileSync(new URL("../servers/manifest.toml", import.meta.url), "utf8"));
  assert.deepEqual(Object.keys(manifest), ["node", "rust-analyzer", "taplo", "slint-lsp", "js-debug", "codelldb", "git", "claude-agent-acp", "codex-acp"]);
  assert.deepEqual(Object.keys(manifest).filter((id) => manifest[id].optional), ["codelldb", "git", "claude-agent-acp", "codex-acp"], "not in the installer");
  for (const [id, m] of Object.entries(manifest)) {
    assert.ok(m.version && m.license, id);
    if (m.npm) {
      // An npm module: its version is the one its shipped package.json pins, its lockfile carries the integrity.
      const dir = new URL(`../servers/agents/${id}/`, import.meta.url);
      assert.equal(JSON.parse(readFileSync(new URL("package.json", dir), "utf8")).dependencies[m.npm], m.version, id);
      const lock = JSON.parse(readFileSync(new URL("package-lock.json", dir), "utf8"));
      assert.equal(lock.packages[`node_modules/${m.npm}`].version, m.version, id);
      assert.ok(Object.entries(lock.packages).every(([path, p]) => !path || p.integrity), `${id}: every package has its integrity`);
      continue;
    }
    // `platforms`: a module offered on some platforms only (MinGit: Windows).
    for (const p of m.platforms ?? PLATFORMS) {
      assert.match(m[p]?.url ?? "", /^https:\/\//, `${id} ${p}`);
      assert.match(m[p].sha256, /^[0-9a-f]{64}$/, `${id} ${p}`);
    }
  }
});

test("an interrupted npm ci is redone on the next run", () => {
  const prefix = join(mkdtempSync(join(tmpdir(), "absinthe-npm-")), "npm");
  let runs = 0;
  const interrupted = (p) => {
    runs++;
    mkdirSync(join(p, "node_modules"));
    throw new Error("npm ci interrompu");
  };
  const ok = (p) => {
    runs++;
    mkdirSync(join(p, "node_modules"), { recursive: true });
  };
  assert.throws(() => installNpm(prefix, "{}", "lock 1", interrupted, quiet), /interrompu/);
  installNpm(prefix, "{}", "lock 1", ok, quiet);
  assert.equal(runs, 2, "redone, although node_modules and the lockfile were there");
  installNpm(prefix, "{}", "lock 1", ok, quiet);
  assert.equal(runs, 2, "done: skipped");
  installNpm(prefix, "{}", "lock 2", ok, quiet);
  assert.equal(runs, 3, "a new lockfile");
});

test("an update looks for the file of the new version", () => {
  const js = "https://github.com/microsoft/vscode-js-debug/releases/download/v1.140.1/js-debug-dap-v1.140.1.tar.gz";
  assert.equal(latestAsset(js, "1.140.1", "1.141.0"), "js-debug-dap-v1.141.0.tar.gz");
  const ra = "https://github.com/rust-lang/rust-analyzer/releases/download/2026-11-30/rust-analyzer-x86_64-pc-windows-msvc.zip";
  assert.equal(latestAsset(ra, "2026-11-30", "2026-12-07"), "rust-analyzer-x86_64-pc-windows-msvc.zip", "a name without its version");
});

test("an npm module is installed whole from its shipped lockfile, or not at all", () => {
  const dir = mkdtempSync(join(tmpdir(), "absinthe-npm-module-"));
  const dest = join(dir, ".nouveau-claude-agent-acp");
  const failing = (p) => {
    mkdirSync(join(p, "node_modules"));
    throw new Error("npm ci : intégrité refusée");
  };
  assert.throws(() => installNpmModule(dest, "{}", "lock", "0.115.0", failing, quiet), /intégrité/);
  assert.deepEqual(readdirSync(dir), [], "nothing left, not even a partial folder");
  const seen = [];
  installNpmModule(dest, '{"name":"m"}', "lock 1", "0.115.0", (p) => seen.push(readFileSync(join(p, "package-lock.json"), "utf8")), quiet);
  assert.deepEqual(seen, ["lock 1"], "npm ci runs on the shipped lockfile");
  assert.equal(readFileSync(join(dest, "version"), "utf8"), "0.115.0");
  assert.deepEqual(readdirSync(dir), [".nouveau-claude-agent-acp"]);
});

test("a file beside the agents' folders (macOS .DS_Store) is not a module", () => {
  const dir = mkdtempSync(join(tmpdir(), "absinthe-agents-"));
  mkdirSync(join(dir, "codex-acp"));
  writeFileSync(join(dir, ".DS_Store"), "");
  assert.deepEqual(agentModules(dir), ["codex-acp"]);
});

test("shipped schemas never point at the network", () => {
  const cargo = JSON.stringify({
    $id: "https://www.schemastore.org/cargo.json",
    properties: {
      lints: { $ref: "https://www.schemastore.org/cargo-lints-rust.json#/definitions/x", description: "kept" },
      tool: { $ref: "https://json.schemastore.org/tsconfig" },
      metadata: { properties: { quikrun: { $ref: "https://www.schemastore.org/quikrun.json", type: "object" } } },
      local: { $ref: "#/definitions/Build" },
    },
  });
  const out = JSON.parse(offlineSchema(cargo, ["cargo.json", "cargo-lints-rust.json", "tsconfig.json"]));
  assert.equal(out.$id, undefined, "relative references stay local");
  assert.deepEqual(out.properties.lints, { $ref: "cargo-lints-rust.json#/definitions/x", description: "kept" });
  assert.deepEqual(out.properties.tool, { $ref: "tsconfig.json" }, "named without .json");
  assert.deepEqual(out.properties.metadata.properties.quikrun, { type: "object" }, "not shipped: left unchecked");
  assert.deepEqual(out.properties.local, { $ref: "#/definitions/Build" });
});

test("the HTML server finds TypeScript's libraries where it looks for them", () => {
  const prefix = mkdtempSync(join(tmpdir(), "absinthe-html-"));
  const lib = join(prefix, "node_modules", "typescript", "lib");
  mkdirSync(lib, { recursive: true });
  mkdirSync(join(prefix, "node_modules", "vscode-langservers-extracted"));
  writeFileSync(join(lib, "lib.dom.d.ts"), "interface Document {}");
  writeFileSync(join(lib, "tsserver.js"), "");
  htmlScriptLibs(prefix);
  assert.deepEqual(readdirSync(join(prefix, "node_modules", "node_modules", "typescript", "lib")), ["lib.dom.d.ts"], "the libraries only");
});
