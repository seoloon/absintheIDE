#!/usr/bin/env node
// The terminal's completion specifications (conception phase 3 §7): `@withfig/autocomplete` (MIT) at a pinned
// version, converted to plain JSON in `crates/project/fig/` (versioned, embedded by `absinthe_project::complete`).
//
// Author's rule: the specifications' « generators » are NEVER run. This script keeps only data: every function is
// dropped, and each generator becomes `{ template }` (paths, folders, history: the core's own sources) or
// `{ known: "<name>" }` (git branches, package scripts, Cargo targets…: what the core already knows), or is dropped.
// No `script` survives, not even as text.
//
// Usage: node scripts/fig-specs.mjs   (needs `npm` and `tar`; downloads into a temporary folder outside the repo)
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const VERSION = "2.692.3";
/** The initial set (`tauri` only if the package has it). `ls`, `cd`, `cat`: paths. */
export const COMMANDS = ["cargo", "rustup", "rustc", "git", "gh", "npm", "npx", "pnpm", "yarn", "bun", "node", "uv", "pip", "python",
  "docker", "docker-compose", "next", "vite", "tauri", "ls", "cd", "cat"];

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "crates", "project", "fig");

/** Keys kept, by kind of node; anything else (icons, priorities, `insertValue`, functions…) is dropped. */
const KEEP = {
  command: ["name", "description", "subcommands", "options", "args", "loadSpec", "hidden"],
  option: ["name", "description", "args", "isPersistent", "isRepeatable", "hidden"],
  arg: ["name", "description", "suggestions", "template", "generators", "isOptional", "isVariadic", "isCommand"],
  suggestion: ["name", "description", "hidden"],
};
/** Flags kept as booleans (`isRepeatable: 2` means « twice at most »: repeatable). */
const FLAGS = ["hidden", "isPersistent", "isRepeatable", "isOptional", "isVariadic", "isCommand"];

/** The text of a generator's script (read, never run), to recognise what it lists. */
const scriptText = (g) => (typeof g.script === "function" ? g.script.toString() : JSON.stringify(g.script ?? ""));

/** What the core knows that this generator would have listed, or `undefined` (the generator is dropped).
 * `options`: the names of the option the argument belongs to (`--bin`). */
export function knownOf(command, g, options) {
  const s = scriptText(g);
  if (["git", "gh", "pnpm"].includes(command)) {
    if (/"stash"/.test(s)) return undefined;
    if (/"branch"/.test(s)) return "git:branches";
    if (/"remote","-v"/.test(s)) return "git:remotes";
    if (/"tag"/.test(s)) return "git:tags";
    if (/"status","--short"|"diff","--cached","--name-only"/.test(s)) return "git:changed";
  }
  if (["npm", "pnpm", "yarn", "bun"].includes(command) && /cat package\.json/.test(s)) return "scripts";
  if (command === "cargo") {
    if (/"metadata","--format-version","1","--no-deps"/.test(s)) return "cargo:packages";
    if (typeof g.custom === "function") {
      for (const [flag, name] of [["--bin", "cargo:bins"], ["--example", "cargo:examples"], ["--test", "cargo:tests"], ["--bench", "cargo:benches"]]) {
        if (options.includes(flag)) return name;
      }
    }
  }
  // Phase 5 (Docker): no source yet, the marker waits for one (`CompletionSource`).
  if (command === "docker" && /"docker","ps"/.test(s)) return "docker:containers";
  if (command === "docker" && /"docker","image","ls"|"docker","images"/.test(s)) return "docker:images";
  return undefined;
}

/** The generator as data: `{ template }`, `{ known }` or `undefined`. */
export function reduceGenerator(command, g, options) {
  if (g.template) return { template: g.template };
  // Custom generators that list paths (`cd`'s folders, `node`'s and `python`'s scripts).
  if (typeof g.custom === "function" && command === "cd") return { template: "folders" };
  if (typeof g.custom === "function" && (command === "node" || command === "python")) return { template: "filepaths" };
  const known = knownOf(command, g, options);
  return known ? { known } : undefined;
}

/** `node` (of `kind`) as plain data. `options`: the enclosing option's names (for an argument). */
export function convert(command, node, kind = "command", options = []) {
  if (typeof node === "string") return node;
  if (!node || typeof node !== "object") return undefined;
  const res = {};
  for (const key of KEEP[kind]) {
    let v = node[key];
    if (v === undefined || typeof v === "function") continue;
    if (key === "name") {
      v = [v].flat().filter((n) => typeof n === "string");
      if (!v.length) continue;
      if (v.length === 1) v = v[0];
    } else if (key === "subcommands") v = v.map((x) => convert(command, x, "command")).filter(Boolean);
    else if (key === "options") v = v.map((x) => convert(command, x, "option")).filter(Boolean);
    else if (key === "args") {
      const names = kind === "option" ? [node.name].flat() : [];
      v = [v].flat().map((x) => convert(command, x, "arg", names)).filter(Boolean);
      if (v.length === 1) v = v[0];
    } else if (key === "suggestions") v = [v].flat().map((x) => convert(command, x, "suggestion")).filter(Boolean);
    else if (key === "generators") {
      v = [v].flat().map((g) => reduceGenerator(command, g, options)).filter(Boolean);
      if (!v.length) continue;
    } else if (key === "loadSpec" && typeof v !== "string") continue;
    else if (FLAGS.includes(key)) {
      if (!v) continue;
      v = true;
    }
    if (Array.isArray(v) && !v.length) continue;
    res[key] = v;
  }
  return res;
}

async function main() {
  const tmp = mkdtempSync(join(tmpdir(), "absinthe-fig-"));
  try {
    execFileSync(process.platform === "win32" ? "npm.cmd" : "npm", ["pack", `@withfig/autocomplete@${VERSION}`, "--pack-destination", tmp], { stdio: "inherit", shell: process.platform === "win32" });
    execFileSync("tar", ["-xzf", `withfig-autocomplete-${VERSION}.tgz`], { cwd: tmp, stdio: "inherit" });
    const build = join(tmp, "package", "build");
    mkdirSync(out, { recursive: true });
    let total = 0;
    for (const name of COMMANDS) {
      const file = join(build, `${name}.js`);
      if (!existsSync(file)) {
        console.log(`${name} : absente de @withfig/autocomplete ${VERSION}`);
        continue;
      }
      // Importing runs the module's top level (it builds the spec object); nothing in it is called afterwards.
      const spec = (await import(pathToFileURL(file).href)).default;
      const json = JSON.stringify(convert(name, spec));
      if (/"(script|custom|postProcess)":/.test(json)) throw new Error(`${name} : un générateur a survécu à la conversion`);
      writeFileSync(join(out, `${name}.json`), json + "\n");
      total += json.length + 1;
      console.log(`${name}.json : ${json.length} octets`);
    }
    copyFileSync(join(tmp, "package", "LICENSE"), join(out, "LICENSE"));
    writeFileSync(join(out, "VERSION"), `@withfig/autocomplete ${VERSION}\n`);
    console.log(`total : ${total} octets`);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
