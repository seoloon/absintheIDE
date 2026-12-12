// node scripts/release/build.mjs — builds and signs the installers of THIS machine (conception phase 6 §4.1).
// Needs: versions consistent, a clean tracked tree, tag v<version> on HEAD, TAURI_SIGNING_PRIVATE_KEY (the key or its
// path) and TAURI_SIGNING_PRIVATE_KEY_PASSWORD in the environment or in .env. Output: target/release/<platform>/<version>/ with the installers, their
// signatures and one `latest-<platform>.json` fragment each (read by upload.mjs and publish-channel.mjs).
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { fail, git, mismatches, readVersions, releaseDir } from "./lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/** Why a build must not start (empty: it can). Pure over its inputs, so it is tested. */
export function refusals({ mismatched, dirty, tags, version, env }) {
  const out = [];
  if (mismatched.length) out.push(`versions divergentes :\n  ${mismatched.join("\n  ")}`);
  if (dirty) out.push("l'arbre Git a des modifications non commitées (fichiers suivis)");
  if (!tags.includes(`v${version}`)) out.push(`l'étiquette v${version} n'est pas sur HEAD (git pull --tags, puis git checkout v${version} ou un commit après lui)`);
  if (!env.TAURI_SIGNING_PRIVATE_KEY) out.push("TAURI_SIGNING_PRIVATE_KEY absente : la clé de l'updater (ou son chemin) doit être dans l'environnement, jamais dans le dépôt");
  if (env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD === undefined) out.push("TAURI_SIGNING_PRIVATE_KEY_PASSWORD absente (chaîne vide si la clé n'a pas de phrase secrète)");
  return out;
}

const pnpm = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
const targetDir = process.env.CARGO_TARGET_DIR ?? join(root, "target");

/** Stops when `version` must not be built here (`refusals`). */
export function refuse(version) {
  const problems = refusals({
    mismatched: mismatches(root),
    dirty: git(root, "status", "--porcelain", "--untracked-files=no") !== "",
    tags: git(root, "tag", "--points-at", "HEAD").split(/\s+/),
    version,
    env: process.env,
  });
  if (problems.length) fail(`Build refusé :\n- ${problems.join("\n- ")}`);
}

function main() {
  const version = readVersions(root)["src-tauri/tauri.conf.json"];
  refuse(version);

  const out = releaseDir(root, version);
  mkdirSync(out, { recursive: true });
  // What to build here: tauri's --target (none: this machine's), the updater's platform key, the bundles, where they land.
  const jobs = process.platform === "win32"
    ? [{ target: null, platform: "windows-x86_64-nsis", bundles: "nsis", dir: "nsis", artifact: /-setup\.exe$/ }]
    : [["aarch64-apple-darwin", "darwin-aarch64", "aarch64"], ["x86_64-apple-darwin", "darwin-x86_64", "x64"]].map(([target, platform, arch]) => ({ target, platform, arch, bundles: "app,dmg", dir: "macos", artifact: /\.app\.tar\.gz$/, dmgDir: "dmg" }));
  for (const job of jobs) {
    execFileSync(pnpm, ["tauri", "build", "--bundles", job.bundles, ...(job.target ? ["--target", job.target] : [])], { cwd: root, stdio: "inherit", shell: process.platform === "win32", env: process.env });
    const bundle = join(targetDir, ...(job.target ? [job.target] : []), "release", "bundle");
    // The bundle folder keeps older builds: only this version's file (the macOS archive carries no version).
    const find = (dir, re) => readdirSync(join(bundle, dir)).find((f) => re.test(f) && (f.endsWith(".app.tar.gz") || f.includes(`_${version}_`)));
    const file = find(job.dir, job.artifact);
    const sig = file && existsSync(join(bundle, job.dir, `${file}.sig`)) ? readFileSync(join(bundle, job.dir, `${file}.sig`), "utf8").trim() : null;
    if (!file || !sig) fail(`Artefact signé introuvable dans ${join(bundle, job.dir)} : createUpdaterArtifacts est-il actif ?`);
    // The macOS archive has the same name for both architectures: the name carries it.
    const name = job.arch ? `Absinthe_${version}_${job.arch}.app.tar.gz` : file;
    copyFileSync(join(bundle, job.dir, file), join(out, name));
    writeFileSync(join(out, `${name}.sig`), sig);
    if (job.dmgDir) {
      const dmg = find(job.dmgDir, /\.dmg$/);
      if (dmg) copyFileSync(join(bundle, job.dmgDir, dmg), join(out, dmg));
    }
    writeFileSync(join(out, `latest-${job.platform}.json`), JSON.stringify({ platform: job.platform, signature: sig, file: name }, null, 2));
  }
  console.log(`Artefacts dans ${out}. Suite : pnpm release:upload ${version}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
