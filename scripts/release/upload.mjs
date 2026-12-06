// node scripts/release/upload.mjs <version> — creates (or completes) the DRAFT GitHub release v<version> with its
// CHANGELOG.md section as notes and uploads this machine's artifacts. Run once on each build machine.
import { readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { changelogSection, fail, gh, REPO, SEMVER } from "./lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** `gh release create` arguments for the draft; a beta version is marked as a pre-release. */
export function createArgs(version, notes) {
  return ["release", "create", `v${version}`, "--repo", REPO, "--draft", "--title", `Absinthe ${version}`, "--notes", notes, ...(version.includes("-") ? ["--prerelease"] : [])];
}

function main() {
  const version = process.argv[2];
  if (!version || !SEMVER.test(version)) fail("usage : node scripts/release/upload.mjs <version>");
  const notes = changelogSection(root, version);
  if (!notes || notes === "-") fail(`La section ${version} de CHANGELOG.md est vide : écrivez les notes de version d'abord.`);
  const dir = join(process.env.ABSINTHE_RELEASE_DIR ?? (process.platform === "win32" ? "D:/DEV/_build/release" : join(process.env.HOME ?? "", "absinthe-release")), version);
  const files = readdirSync(dir).filter((f) => !f.startsWith("latest-")).map((f) => join(dir, f));
  const fragments = readdirSync(dir).filter((f) => f.startsWith("latest-")).map((f) => join(dir, f));
  let exists = true;
  try { gh(root, "release", "view", `v${version}`, "--repo", REPO); } catch { exists = false; }
  if (!exists) gh(root, ...createArgs(version, notes));
  gh(root, "release", "upload", `v${version}`, "--repo", REPO, "--clobber", ...files, ...fragments);
  console.log(`Brouillon v${version} à jour. Relisez-le sur GitHub, publiez-le, puis : pnpm release:channel ${version} stable|beta`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
