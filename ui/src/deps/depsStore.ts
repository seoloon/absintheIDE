// The window's view of its project's dependencies (conception phase 3 §6): the core lists (`deps_list`, when the panel
// opens), checks (`deps_check`, on demand: network) and sends `depsUpdated` after a check or when a manifest or a
// lockfile changed; this store mirrors it. A change is the manager's command, shown (`deps_command`), confirmed, then
// typed in a visible terminal (`deps_run`): the IDE never writes a manifest or a lockfile.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { PanelInfo } from "../dock/types.ts";
import type { ToolHint } from "../lib/core.ts";

export type Manager = "cargo" | "npm" | "pnpm" | "yarn" | "bun" | "uv" | "pip";
export type DepKind = "normal" | "dev" | "build" | "optional" | "peer";
export interface Issue { severity: string; id: string; title: string; url: string | null }
/** `dir`: its manifest's folder, relative to the root (`""`: the root). */
export interface Dependency {
  name: string; manager: Manager; dir: string; kind: DepKind; requirement: string; resolved: string | null;
  latest: string | null; latestCompatible: string | null; issues: Issue[];
  rename: string | null; inherited: boolean; target: string | null; registry: boolean;
}
/** One manager in one folder; `missing`: the manager is not in the PATH (how to install it). */
export interface DepSection {
  manager: Manager; dir: string; manifest: string; lockfile: string | null; deps: Dependency[];
  error: string | null; note: string | null; missing: ToolHint | null;
}
export interface DepsView { sections: DepSection[]; checking: boolean; checked: boolean }
export type DepAction =
  | { kind: "add"; name: string; version: string | null; dev: boolean }
  | { kind: "update"; name: string; to: string; table: DepKind }
  | { kind: "remove"; name: string; table: DepKind };
/** What an action types, where, the files it changes (relative to the root), and what else it changes (`note`). */
export interface CommandLine { line: string; cwd: string; touches: string[]; note: string | null }

export const deps = {
  list: (window: string) => invoke<DepsView>("deps_list", { window }),
  check: (window: string) => invoke<void>("deps_check", { window }),
  cancel: (window: string) => invoke<void>("deps_cancel", { window }),
  command: (window: string, manager: Manager, dir: string, action: DepAction) => invoke<CommandLine>("deps_command", { window, manager, dir, action }),
  run: (window: string, manager: Manager, dir: string, action: DepAction) => invoke<PanelInfo>("deps_run", { window, manager, dir, action }),
};

/** `a` > `b`, comparing the numbers of `1.2.3` (a prerelease suffix ignored). */
export function newer(a: string | null, b: string | null): boolean {
  if (!a || !b) return false;
  const n = (v: string) => v.replace(/^[^\d]*/, "").split(/[.+-]/).slice(0, 3).map((x) => Number.parseInt(x, 10) || 0);
  const [x, y] = [n(a), n(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

/** How far `to` is from `from`: a new major (or a new minor of `0.x`, breaking as well), a minor, a patch. */
export function level(from: string, to: string): "major" | "minor" | "patch" {
  const [a, b] = [from, to].map((v) => v.replace(/^[^\d]*/, "").split("."));
  if (a[0] !== b[0] || (a[0] === "0" && a[1] !== b[1])) return "major";
  return a[1] !== b[1] ? "minor" : "patch";
}

/** The updates of `d` newer than what is installed: within its requirement, and the latest. */
export function updatesOf(d: Dependency): { compatible: string | null; latest: string | null } {
  const compatible = newer(d.latestCompatible, d.resolved) ? d.latestCompatible : null;
  const latest = newer(d.latest, d.resolved) && d.latest !== compatible ? d.latest : null;
  return { compatible, latest };
}
export const hasUpdate = (d: Dependency) => newer(d.latest, d.resolved) || newer(d.latestCompatible, d.resolved);

export type DepsFilter = "all" | "updates" | "issues";

/** The sections as the panel shows them: dependencies kept by the filter and the search (name, case ignored). A
 * section with something to say (error, missing manager, note) stays, even with no dependency left. */
export function visibleSections(sections: DepSection[], filter: DepsFilter, query: string): DepSection[] {
  const q = query.trim().toLowerCase();
  const keep = (d: Dependency) =>
    (filter === "all" || (filter === "updates" ? hasUpdate(d) : d.issues.length > 0)) && (!q || d.name.toLowerCase().includes(q));
  return sections
    .map((s) => ({ ...s, deps: s.deps.filter(keep) }))
    .filter((s) => s.deps.length > 0 || s.error || s.missing || s.note || (filter === "all" && !q));
}

/** The dependency key on `pos`'s line of a manifest: a `"name": "…"` inside `dependencies`-like objects of a
 * package.json, a `name = …` under a `[…dependencies]` table of a Cargo.toml (or `[dependencies.name]`). */
export function dependencyKeyAt(file: "package.json" | "Cargo.toml", text: string, pos: number): string | null {
  const from = text.lastIndexOf("\n", pos - 1) + 1;
  const end = text.indexOf("\n", pos);
  const line = text.slice(from, end < 0 ? text.length : end);
  if (file === "Cargo.toml") {
    const headers = [...text.slice(0, from).matchAll(/^\s*\[([^\]\n]+)\]\s*$/gm)];
    const header = /^\s*\[([^\]\n]+)\]\s*$/.exec(line)?.[1] ?? headers[headers.length - 1]?.[1];
    if (!header) return null;
    const own = /(?:^|\.)(?:dev-|build-)?dependencies\.("?)([\w-]+)\1$/.exec(header.trim());
    if (own) return own[2];
    if (!/(?:^|\.)(?:dev-|build-)?dependencies$/.test(header.trim())) return null;
    return /^\s*"?([\w-]+)"?\s*=/.exec(line)?.[1] ?? null;
  }
  // package.json: the innermost object opened before the line must be one of the dependency tables.
  const key = /^\s*"((?:[^"\\]|\\.)*)"\s*:\s*"/.exec(line)?.[1];
  if (key === undefined) return null;
  let depth = 0;
  for (let i = from - 1, inString = false; i >= 0; i--) {
    const ch = text[i];
    if (ch === '"' && text[i - 1] !== "\\") inString = !inString;
    else if (inString) continue;
    else if (ch === "}") depth++;
    else if (ch === "{") {
      if (depth-- > 0) continue;
      const owner = /"(\w+)"\s*:\s*$/.exec(text.slice(Math.max(0, i - 40), i))?.[1];
      return owner && /^(dependencies|devDependencies|optionalDependencies|peerDependencies)$/.test(owner) ? (JSON.parse(`"${key}"`) as string) : null;
    }
  }
  return null;
}

/** The listed dependency of the manifest `file` (relative to the root, `/`-separated) whose key is `key`. */
export function dependencyIn(sections: DepSection[], file: string, key: string): Dependency | undefined {
  const dir = file.includes("/") ? file.slice(0, file.lastIndexOf("/")) : "";
  return sections.flatMap((s) => s.deps).find((d) => d.dir === dir && (d.rename ?? d.name) === key && (file.endsWith("Cargo.toml") ? d.manager === "cargo" : d.manager !== "cargo"));
}

let view: DepsView = { sections: [], checking: false, checked: false };
let failure: string | null = null;
const listeners = new Set<() => void>();
let current: { view: DepsView; failure: string | null } = { view, failure };

/** The store's view (`null`: kept) and why it could not be listed. */
export function setDepsView(v: DepsView | null, f: string | null = null) {
  if (v) view = v;
  failure = f;
  current = { view, failure };
  listeners.forEach((l) => l());
}
export const depsView = () => current;
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};
export const useDeps = () => useSyncExternalStore(subscribe, depsView);

/** Lists the dependencies now (the panel opened, « Actualiser »). */
export const loadDeps = (windowLabel: string) => deps.list(windowLabel).then((v) => setDepsView(v), (e) => setDepsView(null, String(e)));

/** Follows the core's `depsUpdated` for this window's project. */
export function bindDeps(windowLabel: string, workspace: number): () => void {
  setDepsView({ sections: [], checking: false, checked: false });
  const off = listen<{ type: string; workspace: number; deps: DepsView }>("core", ({ payload: e }) => {
    if (e.type === "depsUpdated" && e.workspace === workspace) setDepsView(e.deps);
  }, { target: windowLabel });
  return () => void off.then((f) => f());
}
