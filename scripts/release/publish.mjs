// node scripts/release/publish.mjs [version] — publishes the draft release v<version>, then feeds the updater channel
// (stable, or beta for a suffixed version). Run once, after `release:build` on every machine.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { currentVersion, fail, gh, REPO, SEMVER } from "./lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const version = process.argv[2] ?? currentVersion(root);
if (!SEMVER.test(version)) fail("usage : pnpm release:publish [version]");
const draft = gh(root, "release", "view", `v${version}`, "--repo", REPO, "--json", "isDraft", "--jq", ".isDraft");
if (draft === "true") gh(root, "release", "edit", `v${version}`, "--repo", REPO, "--draft=false", ...(version.includes("-") ? [] : ["--latest"]));
execFileSync(process.execPath, [join(root, "scripts", "release", "publish-channel.mjs"), version], { stdio: "inherit" });
