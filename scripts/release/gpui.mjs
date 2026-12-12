// `pnpm build:gpui`: the Windows installer of the GPUI app (crates/app), unsigned, to try on this machine. It installs
// beside the Tauri app (« Absinthe GPUI », its own data folder). Tauri's CLI only packs here (crates/app/tauri.conf.json:
// same NSIS template, switches and hooks); the app does not use Tauri.
// `--release`: also refuses what `release:build` refuses, signs, and writes the updater fragment `windows-x86_64-gpui`
// beside the release's files; `upload.mjs` and `release:publish` then publish it with them.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
// shortcut: Windows only; the macOS package comes with the app's Apple events (crates/app/src/instance.rs).
if (process.platform !== "win32") {
  console.error("L'installateur GPUI n'existe que pour Windows.");
  process.exit(1);
}
// Only a release loads `.env` (lib.mjs) and its signing key: a local build never reads them.
const release = process.argv.includes("--release") ? { ...(await import("./lib.mjs")), ...(await import("./build.mjs")) } : null;
const version = readFileSync(join(root, "Cargo.toml"), "utf8").match(/\[workspace\.package\][^[]*?\nversion = "([^"]+)"/)[1];
release?.refuse(version);

const run = (program, args, cwd = root) => execFileSync(program, args, { cwd, stdio: "inherit" });
run(process.execPath, ["scripts/fetch-servers.mjs"]);
run("cargo", ["build", "--release", "-p", "absinthe-app"]);
const unsigned = ["--no-sign", "--config", JSON.stringify({ bundle: { createUpdaterArtifacts: false } })];
run(process.execPath, [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), "bundle", "--bundles", "nsis", "--ci", ...(release ? [] : unsigned)], join(root, "crates", "app"));

const built = join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "release", "bundle", "nsis", `Absinthe GPUI_${version}_x64-setup.exe`);
if (!release) {
  console.log(`Installateur (non signé) : ${built}`);
} else {
  const out = release.releaseDir(root, version);
  mkdirSync(out, { recursive: true });
  // GitHub replaces the spaces of a file's name: the channel's URL would not find it.
  const file = `Absinthe-GPUI_${version}_x64-setup.exe`;
  const signature = readFileSync(`${built}.sig`, "utf8").trim();
  copyFileSync(built, join(out, file));
  writeFileSync(join(out, `${file}.sig`), signature);
  writeFileSync(join(out, "latest-windows-x86_64-gpui.json"), JSON.stringify({ platform: "windows-x86_64-gpui", signature, file }, null, 2));
  console.log(`Artefacts dans ${out}. Suite : node scripts/release/upload.mjs ${version}`);
}
