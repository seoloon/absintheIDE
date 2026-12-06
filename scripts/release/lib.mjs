// Shared by the release scripts (conception phase 6 §4.1): where the version lives, the changelog, the channel files.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// `.env` at the repo root (git-ignored): signing key and password; never overrides the real environment.
const envFile = join(fileURLToPath(new URL("../..", import.meta.url)), ".env");
if (existsSync(envFile)) process.loadEnvFile(envFile);

/** Where `release:build` writes and `release:upload` reads: <cargo target>/release/<windows|macos>/<version>. */
export const releaseDir = (root, version) =>
  join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "release", process.platform === "win32" ? "windows" : "macos", version);

export const REPO = "seoloon/absintheIDE";
export const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

const read = (root, f) => readFileSync(join(root, f), "utf8");
const write = (root, f, text) => writeFileSync(join(root, f), text);
const eol = (text) => (text.includes("\r\n") ? "\r\n" : "\n");

/** Cargo manifests that carry a version: the workspace's, and every `path` dependency's pinned requirement. */
function manifests(root) {
  const crates = existsSync(join(root, "crates")) ? readdirSync(join(root, "crates")).map((c) => `crates/${c}/Cargo.toml`) : [];
  return ["Cargo.toml", "src-tauri/Cargo.toml", ...crates].filter((f) => existsSync(join(root, f)));
}
const WORKSPACE = /(\[workspace\.package\][^[]*?\nversion = ")([^"]+)(")/;
const PATH_DEP = /(version = ")([^"]+)(", path = ")/g;

/** Every place a version is written, as `{ where: version }`. */
export function readVersions(root) {
  const v = {
    "src-tauri/tauri.conf.json": JSON.parse(read(root, "src-tauri/tauri.conf.json")).version,
    "ui/package.json": JSON.parse(read(root, "ui/package.json")).version,
    "Cargo.toml [workspace.package]": read(root, "Cargo.toml").match(WORKSPACE)?.[2],
  };
  for (const f of manifests(root)) for (const m of read(root, f).matchAll(PATH_DEP)) v[`${f} (${m.index})`] = m[2];
  return v;
}

/** The version being released (the one Tauri ships). */
export const currentVersion = (root) => readVersions(root)["src-tauri/tauri.conf.json"];

/** The updater channel a version feeds: a suffixed version (-beta.N) is beta only. */
export const channelOf = (version) => (version.includes("-") ? "beta" : "stable");

/** `patch|minor|major` applied to `current` (suffix dropped), or an explicit semver as is. */
export function nextVersion(current, kind) {
  if (SEMVER.test(kind)) return kind;
  const i = ["major", "minor", "patch"].indexOf(kind);
  if (i < 0) return null;
  const n = current.split("-")[0].split(".").map(Number);
  n[i]++;
  for (let j = i + 1; j < 3; j++) n[j] = 0;
  return n.join(".");
}

/** The places whose version differs from `Cargo.toml`'s (empty: consistent). */
export function mismatches(root) {
  const v = readVersions(root);
  const want = v["Cargo.toml [workspace.package]"];
  return Object.entries(v).filter(([, x]) => x !== want).map(([where, x]) => `${where} : ${x} (attendu ${want})`);
}

export function setVersions(root, version) {
  for (const f of ["src-tauri/tauri.conf.json", "ui/package.json"]) {
    const text = read(root, f);
    // Text replacement, not a re-serialization: the file keeps its layout.
    write(root, f, text.replace(/("version": ")[^"]+(")/, `$1${version}$2`));
  }
  for (const f of manifests(root)) {
    write(root, f, read(root, f).replace(WORKSPACE, `$1${version}$3`).replace(PATH_DEP, `$1${version}$3`));
  }
}

/** Adds an empty `## <version>` section to the top of CHANGELOG.md (created if missing); keeps an existing one. */
export function addChangelogSection(root, version, date = new Date().toISOString().slice(0, 10)) {
  const file = "CHANGELOG.md";
  const text = existsSync(join(root, file)) ? read(root, file) : "# Journal des modifications\n\n";
  if (new RegExp(`^## ${version.replace(/[.+]/g, "\\$&")}( |$)`, "m").test(text)) return;
  const nl = eol(text);
  const at = text.search(/^## /m);
  const section = `## ${version} — ${date}${nl}${nl}- ${nl}${nl}`;
  write(root, file, at < 0 ? text.trimEnd() + nl + nl + section : text.slice(0, at) + section + text.slice(at));
}

/** The body of `## <version>` in CHANGELOG.md (up to the next `## `), trimmed; empty when missing. */
export function changelogSection(root, version) {
  const text = existsSync(join(root, "CHANGELOG.md")) ? read(root, "CHANGELOG.md").replace(/\r\n/g, "\n") : "";
  const m = text.match(new RegExp(`^## ${version.replace(/[.+]/g, "\\$&")}[^\\n]*\\n([\\s\\S]*?)(?=^## |$(?![\\s\\S]))`, "m"));
  return m ? m[1].trim() : "";
}

/** `windows-x86_64-nsis` etc. → the entry of the updater's JSON, from the fragments `build.mjs` wrote. */
export function channelJson(version, notes, fragments, pubDate = new Date().toISOString()) {
  const platforms = {};
  for (const f of fragments) {
    platforms[f.platform] = { signature: f.signature, url: `https://github.com/${REPO}/releases/download/v${version}/${f.file}` };
  }
  return { version, notes, pub_date: pubDate, platforms };
}

/** Semver precedence, enough to keep `beta.json` from going back: numbers, then a version without suffix beats one with. */
export function newer(a, b) {
  const parse = (v) => {
    const [core, pre] = v.split("-");
    return { n: core.split(".").map(Number), pre: pre?.split(".") };
  };
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x.n[i] !== y.n[i]) return x.n[i] > y.n[i];
  if (!x.pre || !y.pre) return !x.pre && !!y.pre;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const [p, q] = [x.pre[i], y.pre[i]];
    if (p === q) continue;
    if (p === undefined) return false;
    if (q === undefined) return true;
    const [np, nq] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    if (np && nq) return Number(p) > Number(q);
    return np ? false : nq ? true : p > q;
  }
  return false;
}

export const git = (root, ...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
export const gh = (root, ...args) => execFileSync("gh", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }).trim();

export function fail(message) {
  console.error(message);
  process.exit(1);
}
