// Usage: node scripts/test/gen-big-repo.mjs <empty folder outside this repository> [files=100000] [commits=2000]
// The phase 3 measuring repository (conception §10): a Git repository of `files` text files and `commits` linear
// commits, the same bytes and the same hashes on every run (fixed seed, dates and author), written by `git
// fast-import`, then checked out. The work tree then gets a fixed set of changes: `big/ten_thousand.rs` (10 000
// lines) with one line in 50 changed — the diff measure —, 20 other files changed and 5 untracked files.
// Search words: `needle_unique` in 10 files, `marker_rare` in one file in 100, `fn ` in every file.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { basename, dirname, join, relative, resolve, isAbsolute, sep } from "node:path";
import { fileURLToPath } from "node:url";

const [, , out, filesArg, commitsArg] = process.argv;
if (!out) { console.error("usage: gen-big-repo.mjs <dossier vide> [fichiers=100000] [commits=2000]"); process.exit(2); }
const FILES = +(filesArg ?? 100000), COMMITS = +(commitsArg ?? 2000);
const dir = resolve(out);
const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
// Compared on disk (links and junctions resolved: the folder's nearest existing parent, since it may not exist yet) and
// case-folded where the volume usually ignores case (Windows, macOS).
const fold = (p) => (process.platform === "win32" || process.platform === "darwin" ? p.toLowerCase() : p);
const real = (p) => { let at = p, rest = []; while (!existsSync(at) && dirname(at) !== at) { rest.unshift(basename(at)); at = dirname(at); } return join(realpathSync.native(at), ...rest); };
const rel = relative(fold(realpathSync.native(repo)), fold(real(dir)));
if (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel)) { console.error(`refusé : ${dir} est dans le dépôt ${repo}`); process.exit(2); }
if (existsSync(dir) && readdirSync(dir).length) { console.error(`refusé : ${dir} n'est pas vide`); process.exit(2); }
mkdirSync(dir, { recursive: true });

// mulberry32: the same sequence everywhere.
let seed = 0x5e0100;
const rnd = () => { seed = (seed + 0x6d2b79f5) | 0; let t = seed; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
const pick = (a) => a[Math.floor(rnd() * a.length)];
const WORDS = "alpha beta gamma delta epsilon zeta theta kappa lambda sigma omega river stone cloud ember frost glade harbor island jasper kernel ledger meadow nectar orbit prism quartz raven saddle timber umbra velvet willow yarrow zephyr anchor bramble cinder dune falcon garnet hazel ivory juniper kestrel lantern marble nimbus opal pepper quill russet sable thistle".split(" ");
const EXT = [".rs", ".ts", ".tsx", ".md", ".txt", ".json", ".toml", ".py"];

// 100 top folders × 20 sub folders × 50 files (for 100 000).
const paths = [];
for (let i = 0; paths.length < FILES; i++) {
  const t = i % 100, s = Math.floor(i / 100) % 20;
  paths.push(`crates/${WORDS[t % 50]}${t >= 50 ? "_core" : ""}/${WORDS[(s * 7) % 50]}_${s}/${pick(WORDS)}_${pick(WORDS)}_${i}${EXT[i % EXT.length]}`);
}
paths[0] = "big/ten_thousand.rs";
const needles = new Set(Array.from({ length: 10 }, (_, k) => 1 + Math.floor((k * FILES) / 10)));

function body(i, version) {
  if (i === 0) return Array.from({ length: 10000 }, (_, n) => `fn line_${n}() -> u32 { ${(n * 7 + version) % 1000} } // ${WORDS[n % WORDS.length]}`).join("\n") + "\n";
  const lines = [`// ${paths[i]} v${version}`, `const ID_${i}: u32 = ${i};`];
  const n = 10 + Math.floor(rnd() * 40);
  for (let k = 0; k < n; k++) lines.push(`fn ${pick(WORDS)}_${k}(x: u32) -> u32 { x * ${Math.floor(rnd() * 100)} } // ${pick(WORDS)} ${pick(WORDS)}`);
  if (i % 100 === 7) lines.push("// marker_rare");
  if (needles.has(i)) lines.push("// needle_unique");
  return lines.join("\n") + "\n";
}

const git = (...args) => { const r = spawnSync("git", ["-C", dir, ...args], { encoding: "utf8", maxBuffer: 1 << 26 }); if (r.status) throw new Error(`git ${args.join(" ")}: ${r.stderr}`); return r.stdout.trim(); };
git("init", "-q", "-b", "main");
for (const [k, v] of [["user.name", "Absinthe Perf"], ["user.email", "perf@example.invalid"], ["commit.gpgsign", "false"], ["core.autocrlf", "false"], ["credential.helper", ""], ["gc.auto", "0"]]) git("config", k, v);

const fi = spawn("git", ["-C", dir, "fast-import", "--quiet"], { stdio: ["pipe", "inherit", "inherit"] });
const done = new Promise((ok, ko) => fi.on("close", (c) => (c ? ko(new Error(`fast-import ${c}`)) : ok())));
let buf = [];
const flush = async () => { if (!fi.stdin.write(buf.join(""))) await new Promise((r) => fi.stdin.once("drain", r)); buf = []; };
const data = (s) => `data ${Buffer.byteLength(s)}\n${s}\n`;
const T0 = 1767225600; // 2026-01-01T00:00:00Z
for (let c = 0; c < COMMITS; c++) {
  const when = `${T0 + c * 3600} +0000`;
  buf.push(`commit refs/heads/main\nmark :${c + 1}\nauthor Absinthe Perf <perf@example.invalid> ${when}\ncommitter Absinthe Perf <perf@example.invalid> ${when}\n`);
  buf.push(data(c ? `change ${c}: ${pick(WORDS)} ${pick(WORDS)}` : `initial: ${FILES} files`));
  if (c) buf.push(`from :${c}\n`);
  const touched = c ? Array.from({ length: 1 + Math.floor(rnd() * 5) }, () => Math.floor(rnd() * FILES)) : paths.map((_, i) => i);
  if (!c) buf.push(`M 100644 inline .gitignore\n${data("*.log\n/target/\n")}`);
  for (const i of touched) {
    buf.push(`M 100644 inline ${paths[i]}\n${data(body(i, c))}`);
    if (buf.length > 2000) await flush();
  }
}
await flush();
fi.stdin.end();
await done;
git("reset", "-q", "--hard", "main");

// The work tree's changes (diff, status).
const ten = join(dir, "big/ten_thousand.rs");
writeFileSync(ten, readFileSync(ten, "utf8").split("\n").map((l, n) => (n % 50 === 25 ? `${l} // changed` : l)).join("\n"));
for (let k = 0; k < 20; k++) { const p = join(dir, paths[1 + k * Math.floor(FILES / 21)]); writeFileSync(p, readFileSync(p, "utf8") + "// edited in the work tree\n"); }
for (let k = 0; k < 5; k++) writeFileSync(join(dir, `untracked_${k}.txt`), `new file ${k}\n`);
console.log(JSON.stringify({ dir, files: FILES, commits: COMMITS, head: git("rev-parse", "HEAD"), changed: git("status", "--porcelain").split("\n").length }));
