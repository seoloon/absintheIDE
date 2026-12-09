// `pnpm dev:gpui [folder]`: builds and runs the GPUI app (crates/app) in release (debug builds are too slow for the editor).
// Honors CARGO_TARGET_DIR (keep it off the system disk); the build skips LTO and debug info for speed; the shipped language
// servers of src-tauri/resources are used unless ABSINTHE_SERVERS_DIR says otherwise. No hot reload: run it again after a change.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join, resolve } from "node:path";

const platform = process.platform === "win32" ? "windows-x64" : process.arch === "arm64" ? "macos-arm64" : "linux-x64";
const servers = resolve("src-tauri", "resources", "servers", platform);
const env = {
  CARGO_PROFILE_RELEASE_LTO: "false",
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "16",
  CARGO_PROFILE_RELEASE_DEBUG: "0",
  CARGO_INCREMENTAL: "0",
  ...(existsSync(servers) ? { ABSINTHE_SERVERS_DIR: servers } : {}),
  ...process.env,
};
const run = spawnSync("cargo", ["run", "--release", "-p", "absinthe-app", "--", ...process.argv.slice(2).map((a) => resolve(a))], { stdio: "inherit", env });
process.exit(run.status ?? 1);
