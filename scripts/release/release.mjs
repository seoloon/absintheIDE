// node scripts/release/release.mjs <patch|minor|major|x.y.z[-beta.N]> — bump, changelog, commit, tag and push in one go.
// The CHANGELOG section is filled from the commit subjects since the previous tag (edit it on GitHub before publishing).
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { addChangelogSection, currentVersion, fail, git, mismatches, nextVersion, setVersions } from "./lib.mjs";
import { readFileSync, writeFileSync } from "node:fs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const run = (cmd, ...args) => execFileSync(cmd, args, { cwd: root, stdio: "inherit", shell: process.platform === "win32" && cmd !== "git" });

const bad = mismatches(root);
if (bad.length) fail(`versions divergentes avant de commencer :\n${bad.join("\n")}`);
const current = currentVersion(root);
const version = nextVersion(current, process.argv[2] ?? "");
if (!version) fail("usage : pnpm release <patch|minor|major|x.y.z[-beta.N]>");
if (git(root, "status", "--porcelain", "--untracked-files=no")) fail("l'arbre Git a des modifications non commitées (fichiers suivis) : commitez-les d'abord.");
const branch = git(root, "rev-parse", "--abbrev-ref", "HEAD");
if (branch !== "main") fail(`il faut être sur main (actuellement ${branch}).`);

let since = "";
try { since = git(root, "describe", "--tags", "--abbrev=0", "--match", "v*"); } catch { /* first release: whole history */ }
const subjects = git(root, "log", since ? `${since}..HEAD` : "HEAD", "--no-merges", "--pretty=- %s").split("\n").filter((l) => l && !l.startsWith("- chore(release)")).join("\n");

setVersions(root, version);
addChangelogSection(root, version);
const file = join(root, "CHANGELOG.md");
const text = readFileSync(file, "utf8");
const nl = text.includes("\r\n") ? "\r\n" : "\n";
writeFileSync(file, text.replace(new RegExp(`(## ${version.replace(/\./g, "\\.")} — [^\\r\\n]*\\r?\\n\\r?\\n)- (\\r?\\n)`), `$1${(subjects || "- Mise à jour.").replace(/\n/g, nl)}${nl}`));

try {
  run("cargo", "check", "--workspace"); // refreshes Cargo.lock; a broken build must not be tagged
} catch {
  run("git", "checkout", "--", ".");
  fail("cargo check a échoué : changements de version annulés.");
}
run("git", "commit", "-am", `chore(release): v${version}`);
run("git", "tag", "-a", `v${version}`, "-m", `v${version}`); // annotated: a bare tag fails under tag.gpgSign
run("git", "push", "origin", branch, "--follow-tags");
console.log(`\nv${version} commité, étiqueté et poussé. Sur chaque machine (Windows, Mac) : git pull --tags puis pnpm release:build. Ensuite : pnpm release:publish.`);
