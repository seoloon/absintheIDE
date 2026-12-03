// node --test scripts/fetch-servers.test.mjs (also run by `pnpm -C ui test`)
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { install, parseManifest, PLATFORMS } from "./fetch-servers.mjs";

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
    await assert.rejects(install({ url, sha256: "0".repeat(64) }, join(dir, "taplo"), "taplo", "0.10.0"), /SHA-256/);
    assert.deepEqual(readdirSync(dir), [], "nothing written, not even a partial folder");

    const sha256 = createHash("sha256").update(body).digest("hex");
    await install({ url, sha256 }, join(dir, "taplo"), "taplo", "0.10.0");
    const exe = process.platform === "win32" ? "taplo.exe" : "taplo";
    assert.equal(readFileSync(join(dir, "taplo", exe), "utf8"), "binaire");
    assert.equal(readFileSync(join(dir, "taplo", "version"), "utf8"), "0.10.0");
    assert.deepEqual(readdirSync(dir), ["taplo"]);
  });
});

test("the manifest pins every program for every platform", () => {
  const manifest = parseManifest(readFileSync(new URL("../servers/manifest.toml", import.meta.url), "utf8"));
  assert.deepEqual(Object.keys(manifest), ["node", "rust-analyzer", "taplo", "slint-lsp"]);
  for (const [id, m] of Object.entries(manifest)) {
    assert.ok(m.version && m.license, id);
    for (const p of PLATFORMS) {
      assert.match(m[p]?.url ?? "", /^https:\/\//, `${id} ${p}`);
      assert.match(m[p].sha256, /^[0-9a-f]{64}$/, `${id} ${p}`);
    }
  }
});
