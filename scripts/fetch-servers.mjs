// Language servers shipped with the IDE (conception §7). No dependency: it also runs from the app's resources.
//
//   node scripts/fetch-servers.mjs [--dev]
//     Build (scripts/dev.mjs, scripts/release/build.mjs): downloads Node and the native servers of servers/manifest.toml,
//     checks their SHA-256, installs servers/package-lock.json with that Node's npm (`npm ci`), all into
//     crates/app/resources/servers/<platform>/ (ignored by git), and writes THIRD_PARTY_LICENSES.md. Returns at once
//     when nothing changed. --dev: a failure only warns (servers then come from PATH) and the dev loop goes on.
//
//   <shipped node> fetch-servers.mjs update <dest> <module> [<npm package>]
//     « Mettre à jour » (Réglages › Modules), run by the IDE: the module's latest version, installed as <dest>.
//
//   <shipped node> fetch-servers.mjs install <dest> <module>
//     « Installer » (Réglages › Modules): a module the installer does not ship (`optional`, codelldb), at the
//     manifest's version, checked against its SHA-256; an npm module (`npm`, the agents' ACP adapters) by `npm ci` of
//     its shipped lockfile (agents/<module>/), npm checking each package's integrity.

import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gunzipSync } from "node:zlib";

export const PLATFORMS = ["windows-x64", "macos-arm64", "macos-x64"];
const SCRIPT = fileURLToPath(import.meta.url);
// The system's bsdtar reads .zip and .tar.gz (Windows 10+, macOS); not Git's GNU tar, which may come first in PATH.
const TAR = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:/Windows", "System32", "tar.exe") : "tar";

/** The manifest's TOML subset: `[a]` / `[a.b]` tables, and `key = <string or list of strings>` lines (JSON syntax). */
export function parseManifest(text) {
  const out = {};
  let table = null;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const header = line.match(/^\[([\w-]+)(?:\.([\w-]+))?\]$/);
    if (header) {
      const [, a, b] = header;
      out[a] ??= {};
      table = b ? (out[a][b] = {}) : out[a];
      continue;
    }
    const kv = line.match(/^([\w-]+)\s*=\s*(.+)$/);
    if (!kv || !table) throw new Error(`manifest.toml : ligne illisible : ${line}`);
    table[kv[1]] = JSON.parse(kv[2]);
  }
  return out;
}

/** The platform built for: the one `build.mjs` packs (ABSINTHE_PLATFORM), else this machine. */
export function platform() {
  const os = { win32: "windows", darwin: "macos" }[process.platform] ?? process.platform;
  return process.env.ABSINTHE_PLATFORM ?? `${os}-${process.arch}`;
}

const say = (text) => console.log(`[serveurs] ${text}`);
const read = (file) => (existsSync(file) ? readFileSync(file, "utf8") : null);
/** Rewriting an unchanged file would copy it again into every package. */
function writeIfChanged(file, text) {
  if (read(file) !== text) writeFileSync(file, text);
}

async function download(url) {
  const res = await fetch(url, { headers: { "User-Agent": "AbsintheIDE" } });
  if (!res.ok) throw new Error(`${url} : HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

function run(cmd, args) {
  const r = spawnSync(cmd, args, { stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) throw new Error(`${basename(cmd)} ${args.join(" ")} : ${r.error?.message ?? `code ${r.status}`}`);
}

const hashOf = (data) => createHash("sha256").update(data).digest("hex");

/** Downloads `entry.url` and checks its SHA-256 before writing anything, then installs it as `dest`, replaced
 * whole: the archive's content (only its `entry.root` folder, if set), or the `.gz` binary named `name`; plus a
 * `version` file. Without `entry.sha256` it refuses, unless `unverified` (« Mettre à jour » of a publication that
 * publishes none). `log`: progress lines (the tests pass a silent one). */
export async function install(entry, dest, name, version, { unverified = false, log = say } = {}) {
  if (!entry.sha256 && !unverified) throw new Error(`${entry.url} : aucune SHA-256 attendue, rien n'est installé`);
  log(`téléchargement de ${entry.url}`);
  const data = await download(entry.url);
  const sha = hashOf(data);
  if (entry.sha256 && sha !== entry.sha256) throw new Error(`${entry.url} : SHA-256 ${sha} au lieu de ${entry.sha256}, rien n'est installé`);
  const work = `${dest}.part`;
  rmSync(work, { recursive: true, force: true });
  try {
    const out = join(work, "out");
    mkdirSync(out, { recursive: true });
    // A .vsix (codelldb) is a zip.
    if (/\.(zip|vsix|tar\.gz)$/.test(entry.url)) {
      const archive = join(work, basename(new URL(entry.url).pathname));
      writeFileSync(archive, data);
      run(TAR, ["-xf", archive, "-C", out]);
    } else if (entry.url.endsWith(".gz")) {
      const bin = join(out, name + (platform().startsWith("windows") ? ".exe" : ""));
      writeFileSync(bin, gunzipSync(data));
      chmodSync(bin, 0o755);
    } else {
      throw new Error(`${entry.url} : format d'archive inconnu`);
    }
    const src = entry.root ? join(out, entry.root) : out;
    // Debug symbols of Windows builds (15 MB for rust-analyzer): of no use to the IDE.
    for (const f of readdirSync(src)) if (f.endsWith(".pdb")) rmSync(join(src, f));
    writeFileSync(join(src, "version"), version);
    rmSync(dest, { recursive: true, force: true });
    renameSync(src, dest);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** npm of the Node installed in `nodeDir`, never the system's. */
function npm(nodeDir, args) {
  const win = existsSync(join(nodeDir, "node.exe"));
  const node = win ? join(nodeDir, "node.exe") : join(nodeDir, "bin", "node");
  run(node, [join(nodeDir, win ? "node_modules" : "lib/node_modules", "npm", "bin", "npm-cli.js"), ...args]);
}

const NPM_FLAGS = ["--omit=dev", "--ignore-scripts", "--no-audit", "--no-fund"];
/** An agent's adapter: its optional packages bundle the agent itself, which the IDE never installs (it drives the
 * user's own, conception phase 4 §2.3). */
const AGENT_NPM_FLAGS = [...NPM_FLAGS, "--omit=optional"];

/** An npm module (`npm` in the manifest) installed as `dest`, replaced whole: its `package.json` and `lockfile`,
 * `ci(folder)`, then a `version` file. Nothing is left at `dest` if `ci` fails. */
export function installNpmModule(dest, packageJson, lock, version, ci, log = say) {
  const work = `${dest}.part`;
  rmSync(work, { recursive: true, force: true });
  try {
    mkdirSync(work, { recursive: true });
    writeFileSync(join(work, "package.json"), packageJson);
    writeFileSync(join(work, "package-lock.json"), lock);
    log(`npm ci (${basename(dest)}, avec le Node livré)`);
    ci(work);
    writeFileSync(join(work, "version"), version);
    rmSync(dest, { recursive: true, force: true });
    renameSync(work, dest);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** A JSON schema of servers/schemas made to work offline: a reference to another shipped schema (in `shipped`) becomes
 * relative to it, any other remote one is dropped (that part is then not checked), and so is the `$id` that would
 * make relative references remote again. Nothing is ever downloaded by a server reading it. */
export function offlineSchema(text, shipped) {
  const schema = JSON.parse(text);
  delete schema.$id;
  const walk = (v) => {
    if (Array.isArray(v)) return v.forEach(walk);
    if (!v || typeof v !== "object") return;
    if (typeof v.$ref === "string" && /^https?:\/\//.test(v.$ref)) {
      const [url, fragment] = v.$ref.split("#");
      const name = url.split("/").pop();
      const file = name.includes(".") ? name : `${name}.json`;
      if (shipped.includes(file)) v.$ref = fragment === undefined ? file : `${file}#${fragment}`;
      else delete v.$ref;
    }
    Object.values(v).forEach(walk);
  };
  walk(schema);
  return JSON.stringify(schema);
}

/** The HTML server's `<script>` support reads TypeScript's `lib.*.d.ts` (the DOM, ES) from `node_modules/node_modules`
 * next to its package (a path of its own build): copied there from the TypeScript npm installed (3.3 MB). */
export function htmlScriptLibs(prefix) {
  const from = join(prefix, "node_modules", "typescript", "lib");
  const to = join(prefix, "node_modules", "node_modules", "typescript", "lib");
  if (!existsSync(join(prefix, "node_modules", "vscode-langservers-extracted")) || !existsSync(from)) return;
  mkdirSync(to, { recursive: true });
  for (const f of readdirSync(from)) if (/^lib\..*\.d\.ts$/.test(f)) writeIfChanged(join(to, f), readFileSync(join(from, f), "utf8"));
}

/** The shipped Node's folder: <node>/node.exe on Windows, <node>/bin/node elsewhere. */
const shippedNode = () => (process.platform === "win32" ? dirname(process.execPath) : dirname(dirname(process.execPath)));

/** The npm servers of `lock` installed in `prefix` by `ci(prefix)`, unless the last run with this lockfile
 * succeeded: `.done` (the lockfile's hash) is written only once `ci` returned, so an interrupted run is redone. */
export function installNpm(prefix, packageJson, lock, ci, log = say) {
  const done = join(prefix, ".done");
  if (read(done) === hashOf(lock)) return;
  rmSync(prefix, { recursive: true, force: true });
  mkdirSync(prefix, { recursive: true });
  writeFileSync(join(prefix, "package.json"), packageJson);
  writeFileSync(join(prefix, "package-lock.json"), lock);
  log("npm ci (serveurs npm, avec le Node livré)");
  ci(prefix);
  writeFileSync(done, hashOf(lock));
}

/** The modules of servers/agents: its folders only (macOS's Finder leaves a `.DS_Store` file there). */
export function agentModules(dir) {
  return readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name);
}

async function build() {
  const root = dirname(dirname(SCRIPT));
  const plat = platform();
  if (!PLATFORMS.includes(plat)) throw new Error(`pas de serveurs livrés pour ${plat}`);
  const out = join(root, "crates", "app", "resources", "servers", plat);
  const [manifestText, packageJson, lock] = ["manifest.toml", "package.json", "package-lock.json"].map((f) => readFileSync(join(root, "servers", f), "utf8"));
  // The npm modules' files (agents' adapters), installed on demand from the app's resources.
  const agentFiles = agentModules(join(root, "servers", "agents")).flatMap((id) => ["package.json", "package-lock.json"].map((f) => [join("agents", id, f), readFileSync(join(root, "servers", "agents", id, f), "utf8")]));
  const schemas = readdirSync(join(root, "servers", "schemas")).filter((f) => f.endsWith(".json")).map((f) => [f, readFileSync(join(root, "servers", "schemas", f), "utf8")]);
  const stamp = hashOf([manifestText, packageJson, lock, readFileSync(SCRIPT, "utf8"), ...agentFiles.flat(), ...schemas.flat()].join("\0"));
  // `optional` modules are not shipped: installed on demand (« Installer »).
  const manifest = Object.fromEntries(Object.entries(parseManifest(manifestText)).filter(([, m]) => !m.optional));
  const prefix = join(out, "npm");
  // Checked too: a folder deleted by hand since the last run is installed again.
  const installed = Object.entries(manifest).every(([id, m]) => read(join(out, id, "version")) === m.version) && read(join(prefix, ".done")) === hashOf(lock);
  if (installed && read(join(out, ".stamp")) === stamp) return;

  mkdirSync(out, { recursive: true });
  for (const [id, m] of Object.entries(manifest)) {
    if (read(join(out, id, "version")) !== m.version) await install(m[plat], join(out, id), id, m.version);
  }
  installNpm(prefix, packageJson, lock, (p) => npm(join(out, "node"), ["ci", "--prefix", p, ...NPM_FLAGS]));
  htmlScriptLibs(prefix);
  mkdirSync(join(out, "schemas"), { recursive: true });
  for (const [file, text] of schemas) writeIfChanged(join(out, "schemas", file), offlineSchema(text, schemas.map(([f]) => f)));
  // « Mettre à jour » runs this script, with the manifest, from the app's resources.
  writeIfChanged(join(out, "fetch-servers.mjs"), readFileSync(SCRIPT, "utf8"));
  writeIfChanged(join(out, "manifest.toml"), manifestText);
  for (const [file, text] of agentFiles) {
    mkdirSync(dirname(join(out, file)), { recursive: true });
    writeIfChanged(join(out, file), text);
  }
  await licenses(root, manifest, lock, agentFiles);
  writeFileSync(join(out, ".stamp"), stamp);
  say(`prêts dans ${out}`);
}

/** THIRD_PARTY_LICENSES.md: each shipped program, its licence text, and every npm package of the lockfile. */
async function licenses(root, manifest, lock, agentFiles) {
  const md = [
    "# Licences des programmes livrés avec AbsintheIDE",
    "",
    "Généré par `scripts/fetch-servers.mjs` depuis `servers/manifest.toml` et `servers/package-lock.json` : ne pas modifier à la main.",
    "Ces programmes sont livrés tels quels, comme programmes séparés, dans le dossier `servers` de l'application.",
    "",
  ];
  for (const [id, m] of Object.entries(manifest)) {
    const tag = m["windows-x64"].url.match(/releases\/download\/([^/]+)\//)?.[1];
    md.push(`## ${id} ${m.version}`, "", `Licence : ${m.license}. Source : ${m.source ?? `https://github.com/${m.repo}/releases/tag/${tag}`}`, "");
    if (!m.licenses) md.push("Texte complet : fichier `LICENSE` livré avec le programme.", "");
    for (const url of m.licenses ?? []) md.push(`Texte : ${url}`, "", "```text", (await download(url)).toString("utf8").trimEnd(), "```", "");
  }
  md.push("## Serveurs npm", "", "Installés depuis `servers/package-lock.json` ; chaque paquet est livré avec son propre fichier de licence.", "", "| Paquet | Version | Licence |", "|---|---|---|");
  for (const [path, p] of Object.entries(JSON.parse(lock).packages)) {
    if (path) md.push(`| ${path.replace(/^.*node_modules\//, "")} | ${p.version} | ${p.license ?? "non précisée"} |`);
  }
  // Not shipped: installed on demand, without their optional packages (the agents themselves).
  md.push("", "## Modules facultatifs : adaptateurs ACP des agents", "", "Non livrés : installés à la demande (Réglages › Modules) depuis `servers/agents/<module>/package-lock.json`, sans leurs paquets facultatifs (l'agent lui-même, jamais installé par l'IDE) ; chaque paquet est installé avec son propre fichier de licence.");
  for (const [file, text] of agentFiles.filter(([f]) => f.endsWith("package-lock.json"))) {
    md.push("", `### ${basename(dirname(file))}`, "", "| Paquet | Version | Licence |", "|---|---|---|");
    for (const [path, p] of Object.entries(JSON.parse(text).packages)) {
      if (path && !p.optional) md.push(`| ${path.replace(/^.*node_modules\//, "")} | ${p.version} | ${p.license ?? "non précisée"} |`);
    }
  }
  // Compiled into the app (not shipped as programs): kept by hand with `crates/project/Cargo.toml`.
  md.push(
    "",
    "## Bibliothèques Rust de la vérification des dépendances",
    "",
    "Compilées dans l'application (`crates/project`, index de crates.io en HTTPS par le TLS du système : schannel sous Windows, Security.framework sous macOS).",
    "",
    "| Crate | Version | Licence |",
    "|---|---|---|",
    "| reqwest | 0.13.5 | MIT OR Apache-2.0 |",
    "| semver | 1.0.28 | MIT OR Apache-2.0 |",
    "| native-tls | 0.2.18 | MIT OR Apache-2.0 |",
    "| hyper-tls | 0.6.0 | MIT OR Apache-2.0 |",
    "| tokio-native-tls | 0.3.1 | MIT |",
    "| rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 |",
    "| zeroize | 1.9.2 | Apache-2.0 OR MIT |",
    "| schannel (Windows) | 0.1.30 | MIT |",
    "| security-framework (macOS) | 3.7.0 | MIT OR Apache-2.0 |",
    "| security-framework-sys (macOS) | 2.17.0 | MIT OR Apache-2.0 |",
    "",
    "Sous Linux (hors périmètre), native-tls passerait par openssl, openssl-sys, openssl-macros, openssl-probe, foreign-types et vcpkg : présents dans `Cargo.lock`, ils ne sont compilés ni sous Windows ni sous macOS.",
  );
  // The terminal's completion specifications, compiled in as data (`scripts/fig-specs.mjs`).
  const fig = join(root, "crates", "project", "fig");
  md.push(
    "",
    `## ${read(join(fig, "VERSION")).trim()}`,
    "",
    "Spécifications d'autocomplétion du terminal, compilées dans l'application comme données (`crates/project/fig/`, converties en JSON par `scripts/fig-specs.mjs` : ni fonction ni générateur). Licence : MIT. Source : https://github.com/withfig/autocomplete",
    "",
    "```text",
    read(join(fig, "LICENSE")).replace(/\r\n/g, "\n").trimEnd(),
    "```",
    "",
    "## Schémas JSON de SchemaStore",
    "",
    "Complétion et survol de `package.json`, `tsconfig.json`, `jsconfig.json`, `.eslintrc.json`, `.prettierrc.json` et `Cargo.toml` : copies de https://json.schemastore.org (relevées le 2026-12-08, `servers/schemas/`), livrées dans le dossier `servers/schemas` de l'application, références distantes retirées. Les serveurs ne téléchargent aucun schéma : le serveur JSON les demande tous à l'IDE (schémas livrés, fichiers locaux du projet) ; les téléchargements de taplo vont à un proxy local qui refuse. Seule exception : dans un projet de confiance, taplo lit le schéma `file://…` que nomme un fichier TOML (`#:schema`) ou le `.taplo.toml` du projet, partage réseau compris ; en mode restreint, ses schémas sont coupés. Licence : Apache-2.0. Source : https://github.com/SchemaStore/schemastore",
    "",
    "```",
    read(join(root, "servers", "schemas", "LICENSE")).replace(/\r\n/g, "\n").trimEnd(),
    "```",
  );
  writeIfChanged(join(root, "THIRD_PARTY_LICENSES.md"), md.join("\n") + "\n");
}

/** The file of the `latest` publication matching the manifest's `url` of version `pinned` (a name may carry it:
 * js-debug-dap-v1.140.1.tar.gz). */
export function latestAsset(url, pinned, latest) {
  return basename(new URL(url).pathname).replaceAll(pinned, latest);
}

/** The manifest shipped beside this script (in the app's resources), and its entry for `module` on this machine. */
function shippedEntry(module) {
  const m = parseManifest(readFileSync(join(dirname(SCRIPT), "manifest.toml"), "utf8"))[module];
  return [m, m?.[platform()]];
}

/** « Installer »: the manifest's version of `module`, checked against its SHA-256, installed as `dest`. */
async function installPinned(dest, module) {
  const [m, entry] = shippedEntry(module);
  if (m?.npm) {
    const dir = join(dirname(SCRIPT), "agents", module);
    const [packageJson, lock] = ["package.json", "package-lock.json"].map((f) => readFileSync(join(dir, f), "utf8"));
    installNpmModule(dest, packageJson, lock, m.version, (p) => npm(shippedNode(), ["ci", "--prefix", p, ...AGENT_NPM_FLAGS]));
    return;
  }
  if (!entry) throw new Error(`${module} : absent du manifeste pour ${platform()}`);
  await install(entry, dest, module, m.version);
}

/** The latest published version of `module` (an npm package, or a binary of the manifest) installed as `dest`. */
async function update(dest, module, pkg) {
  if (pkg) {
    rmSync(dest, { recursive: true, force: true });
    say(`npm install ${pkg}@latest`);
    npm(shippedNode(), ["install", "--prefix", dest, `${pkg}@latest`, ...(shippedEntry(module)[0]?.npm ? AGENT_NPM_FLAGS : NPM_FLAGS)]);
    htmlScriptLibs(dest);
    return;
  }
  const [m, entry] = shippedEntry(module);
  if (!entry || !m.repo) throw new Error(`${module} : rien à mettre à jour`);
  const release = JSON.parse((await download(`https://api.github.com/repos/${m.repo}/releases/latest`)).toString("utf8"));
  const asset = latestAsset(entry.url, m.version, release.tag_name.replace(/^v/, ""));
  const file = release.assets?.find((a) => a.name === asset);
  if (!file) throw new Error(`${m.repo} ${release.tag_name} : pas de fichier ${asset}`);
  // GitHub publishes each file's SHA-256 (files uploaded since mid-2025); older publications have none.
  const sha256 = file.digest?.startsWith("sha256:") ? file.digest.slice("sha256:".length) : undefined;
  say(sha256 ? `empreinte publiée : ${sha256}` : "aucune empreinte publiée pour ce fichier : il n'est pas vérifié");
  await install({ ...entry, url: file.browser_download_url, sha256 }, dest, module, release.tag_name.replace(/^v/, ""), { unverified: !sha256 });
}

/** Run as a script, not imported (by the tests). Not `import.meta.main`, which Node < 24.2 lacks. */
function isMain() {
  try {
    return pathToFileURL(realpathSync.native(process.argv[1])).href === pathToFileURL(realpathSync.native(SCRIPT)).href;
  } catch {
    return false;
  }
}

if (isMain()) {
  const [mode, ...rest] = process.argv.slice(2);
  try {
    if (mode === "update") await update(...rest);
    else if (mode === "install") await installPinned(...rest);
    else await build();
  } catch (e) {
    if (mode !== "--dev") {
      console.error(`[serveurs] ${e.message}`);
      process.exit(1);
    }
    console.warn(`[serveurs] serveurs livrés non préparés (${e.message}) : ceux du PATH seront utilisés.`);
  }
}
