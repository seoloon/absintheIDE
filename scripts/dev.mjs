// `pnpm dev [folder]`: builds and runs the app from source, in release (debug builds are too slow for the editor) but
// without LTO nor debug info, for speed. Honors CARGO_TARGET_DIR (keep it off the system disk). The shipped language
// servers are downloaded once. No hot reload: run it again after a change. It uses your real settings unless
// ABSINTHE_DATA_DIR names another folder.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { platform } from "./fetch-servers.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
spawnSync(process.execPath, [join(root, "scripts", "fetch-servers.mjs"), "--dev"], { stdio: "inherit" });
const servers = join(root, "crates", "app", "resources", "servers", platform());
const env = {
  CARGO_PROFILE_RELEASE_LTO: "false",
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "16",
  CARGO_PROFILE_RELEASE_DEBUG: "0",
  CARGO_INCREMENTAL: "0",
  ...(existsSync(servers) ? { ABSINTHE_SERVERS_DIR: servers } : {}),
  ...process.env,
};
const run = spawnSync("cargo", ["run", "--release", "-p", "absinthe-app", "--", ...process.argv.slice(2).map((a) => resolve(a))], { cwd: root, stdio: "inherit", env });
process.exit(run.status ?? 1);
