// node scripts/release/publish-channel.mjs <version> <stable|beta> — once the release v<version> is published: builds the
// channel file(s) the IDE reads from the release's `latest-<platform>.json` assets and puts them in the permanent
// release `updates`. `stable` also feeds `beta` (a beta user gets every stable version too, never a lower one).
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { changelogSection, channelJson, channelOf, currentVersion, fail, gh, newer, REPO, SEMVER } from "./lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** The files to write: the channel(s) this version feeds; a channel that already holds a newer version is kept. */
export function channelFiles(channel, json, currentBeta, currentStable) {
  const keeps = (current) => current && newer(current.version, json.version);
  const files = {};
  if (channel === "stable" && !keeps(currentStable)) files["stable.json"] = json;
  if (!keeps(currentBeta)) files["beta.json"] = json;
  return files;
}

function download(dir, tag, pattern) {
  gh(root, "release", "download", tag, "--repo", REPO, "--pattern", pattern, "--dir", dir, "--clobber");
}

function main() {
  const version = process.argv[2] ?? currentVersion(root);
  const channel = process.argv[3] ?? channelOf(version);
  if (!version || !SEMVER.test(version) || !["stable", "beta"].includes(channel)) fail("usage : node scripts/release/publish-channel.mjs <version> <stable|beta>");
  if (channel === "stable" && version.includes("-")) fail("Une version à suffixe (-beta.N) ne va pas dans le canal stable.");
  const dir = mkdtempSync(join(tmpdir(), "absinthe-channel-"));
  download(dir, `v${version}`, "latest-*.json");
  const fragments = gh(root, "release", "view", `v${version}`, "--repo", REPO, "--json", "assets", "--jq", ".assets[].name").split(/\s+/).filter((n) => n.startsWith("latest-"))
    .map((n) => JSON.parse(readFileSync(join(dir, n), "utf8")));
  if (!fragments.length) fail("Aucun fragment latest-*.json dans la publication : lancez release:build puis release:upload sur chaque machine.");
  const json = channelJson(version, changelogSection(root, version), fragments);
  try { gh(root, "release", "view", "updates", "--repo", REPO); } catch {
    // Never « Latest »: that badge belongs to the newest version of the IDE.
    gh(root, "release", "create", "updates", "--repo", REPO, "--latest=false", "--title", "Fichiers de mise à jour", "--notes", "Lus par l'IDE : ne pas supprimer.");
  }
  // A channel file listed but not downloadable stops here: treating it as absent could move the channel back.
  const present = gh(root, "release", "view", "updates", "--repo", REPO, "--json", "assets", "--jq", ".assets[].name").split(/\s+/);
  const current = (name) => {
    if (!present.includes(name)) return null;
    download(dir, "updates", name);
    return JSON.parse(readFileSync(join(dir, name), "utf8"));
  };
  // `--clobber` replaces the asset of the same name: each file is written under its final name.
  for (const [name, content] of Object.entries(channelFiles(channel, json, current("beta.json"), current("stable.json")))) {
    const f = join(dir, name);
    writeFileSync(f, JSON.stringify(content, null, 2));
    gh(root, "release", "upload", "updates", "--repo", REPO, "--clobber", f);
  }
  console.log(`Canal ${channel} : version ${version} publiée (${Object.keys(json.platforms).join(", ")}).`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
