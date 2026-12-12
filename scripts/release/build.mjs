// node scripts/release/build.mjs (`pnpm build`) — builds the installer of THIS machine, unsigned, to try it.
// node scripts/release/build.mjs --release (`pnpm release:build`) — builds and signs the installers of a version
// (conception phase 6 §4.1). Needs: versions consistent, a clean tracked tree, tag v<version> on HEAD,
// TAURI_SIGNING_PRIVATE_KEY (the key or its path) and TAURI_SIGNING_PRIVATE_KEY_PASSWORD in the environment or in .env.
// Output: target/release/<platform>/<version>/ with the installers, their signatures and one `latest-<platform>.json`
// fragment each (read by upload.mjs and publish-channel.mjs).
// The packer is Tauri's CLI (crates/app/tauri.conf.json): NSIS, .app, .dmg and the updater's signatures. The app itself
// does not use Tauri.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { currentVersion, fail, git, loadEnv, mismatches, releaseDir } from "./lib.mjs";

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

/** Stops when `version` must not be built here (`refusals`). */
function refuse(version) {
  const problems = refusals({
    mismatched: mismatches(root),
    dirty: git(root, "status", "--porcelain", "--untracked-files=no") !== "",
    tags: git(root, "tag", "--points-at", "HEAD").split(/\s+/),
    version,
    env: process.env,
  });
  if (problems.length) fail(`Build refusé :\n- ${problems.join("\n- ")}`);
}

const WINDOWS = { target: null, servers: "windows-x64", platform: "windows-x86_64-nsis", bundles: "nsis", dir: "nsis", artifact: /-setup\.exe$/ };
const MACOS = [["aarch64-apple-darwin", "macos-arm64", "darwin-aarch64", "aarch64"], ["x86_64-apple-darwin", "macos-x64", "darwin-x86_64", "x64"]]
  .map(([target, servers, platform, arch]) => ({ target, servers, platform, arch, bundles: "app,dmg", dir: "macos", artifact: /\.app\.tar\.gz$/, dmgDir: "dmg" }));

/** What to build on a machine: everything it can for a release, its own architecture alone otherwise. */
export function jobs(os, arch, release) {
  if (os === "win32") return [WINDOWS];
  if (os !== "darwin") return [];
  return release ? MACOS : MACOS.filter((j) => j.servers === `macos-${arch}`);
}

/** Compiles the app and packs it with the servers of its platform alone; returns the bundles' folder. */
function pack(job, release) {
  const run = (program, args, options = {}) => execFileSync(program, args, { cwd: root, stdio: "inherit", ...options });
  run(process.execPath, ["scripts/fetch-servers.mjs"], { env: { ...process.env, ABSINTHE_PLATFORM: job.servers } });
  const target = job.target ? ["--target", job.target] : [];
  run("cargo", ["build", "--release", "-p", "absinthe-app", ...target]);
  const bundle = { resources: { [`resources/servers/${job.servers}/`]: `servers/${job.servers}/` }, ...(release ? {} : { createUpdaterArtifacts: false }) };
  run(process.execPath, [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), "bundle", "--bundles", job.bundles, "--ci", ...target, "--config", JSON.stringify({ bundle }), ...(release ? [] : ["--no-sign"])], { cwd: join(root, "crates", "app") });
  return join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), ...(job.target ? [job.target] : []), "release", "bundle");
}

function main() {
  const release = process.argv.includes("--release");
  const todo = jobs(process.platform, process.arch, release);
  if (!todo.length) fail("Absinthe se construit sur Windows et macOS.");
  if (!release) {
    for (const job of todo) console.log(`Installateur (non signé) dans ${join(pack(job, false), job.dmgDir ?? job.dir)}`);
    return;
  }
  loadEnv();
  const version = currentVersion(root);
  refuse(version);

  const out = releaseDir(root, version);
  mkdirSync(out, { recursive: true });
  for (const job of todo) {
    const bundle = pack(job, true);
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
  console.log(`Artefacts dans ${out}. Suite : node scripts/release/upload.mjs ${version}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
