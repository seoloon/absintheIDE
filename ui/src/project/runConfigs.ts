import type { ProjectProfile, RunConfig, Script, TaskState } from "../lib/core";

// What the run island and the « Projet détecté » block show, computed from the core's profile (pure: tested).

/** The island's selection: a task (detected script or `run.toml` configuration) or a `launch.toml` configuration. */
export type RunChoice = { kind: "task"; id: string } | { kind: "launch"; name: string };

/** A task of the selector. `display`: its label, with its folder when another task has the same one. */
export interface RunItem { id: string; label: string; display: string; command: string; cwd: string; source: Script["source"] | "run"; debug: string | null }

export const runId = (name: string) => `run:${name}`;

/** `.absinthe/run.toml`'s configurations first (the user's own), then the detected scripts. */
export function runItems(profile: ProjectProfile | null, runs: RunConfig[]): RunItem[] {
  // A name written twice in `run.toml` runs its first entry only (the core says so): listed once.
  const items: RunItem[] = [
    ...runs.filter((r, i) => runs.findIndex((o) => o.name === r.name) === i).map((r): RunItem => ({ id: runId(r.name), label: r.name, display: r.name, command: r.command, cwd: r.cwd ?? "", source: "run", debug: r.debug ?? null })),
    ...(profile?.scripts ?? []).map((s): RunItem => ({ id: s.id, label: s.label, display: s.label, command: s.command, cwd: s.cwd, source: s.source, debug: null })),
  ];
  for (const it of items) {
    if (it.cwd && items.some((o) => o !== it && o.label === it.label)) it.display = `${it.label} · ${it.cwd}`;
  }
  return items;
}

/** The selection kept (if it still exists), else the first task, else the first `launch.toml` configuration. */
export function resolveChoice(saved: RunChoice | null, items: RunItem[], launches: string[]): RunChoice | null {
  if (saved?.kind === "task" && items.some((i) => i.id === saved.id)) return saved;
  if (saved?.kind === "launch" && launches.includes(saved.name)) return saved;
  if (items.length) return { kind: "task", id: items[0].id };
  return launches.length ? { kind: "launch", name: launches[0] } : null;
}

/** A chip of « Projet détecté » (jet-01: `Rust 1.91`, `Tauri 2`, `React · Vite`, `pnpm`); `color`: its dot. */
export interface Chip { id: string; label: string; color: string }

const COLORS: Record<string, string> = {
  rust: "#f97316", tauri: "#facc15", react: "var(--absinthe-syntax-type)", next: "var(--color-text)", slint: "#2379f4",
  python: "#3b82f6", tailwind: "#38bdf8", compose: "#1d63ed",
};

export function chips(profile: ProjectProfile | null): Chip[] {
  if (!profile) return [];
  const techs = profile.technologies;
  const has = (id: string) => techs.some((t) => t.id === id);
  const out: Chip[] = [];
  for (const t of techs) {
    // React with Vite reads as one stack (jet-01); Vite alone keeps its own chip. Tailwind is a styling detail: listed
    // in the detail, not as a chip (the block stays the mockup's one or two rows).
    if ((t.id === "vite" && has("react")) || t.id === "tailwind") continue;
    const label = t.id === "react" && has("vite") ? "React · Vite" : t.version ? `${t.label} ${t.version}` : t.label;
    out.push({ id: t.id, label, color: COLORS[t.id] ?? "var(--absinthe-syntax-type)" });
  }
  // The root's package managers other than Cargo (Rust already says it), once each; a subfolder's (a tool's own
  // `package-lock.json`) shows in the detail.
  for (const m of profile.packageManagers) {
    if (m.kind !== "cargo" && !m.dir && !out.some((c) => c.id === m.kind)) out.push({ id: m.kind, label: m.kind, color: "var(--color-text-muted)" });
  }
  return out;
}

/** « tauri dev · :1420 »: what the status bar shows of a task. */
export function taskLabel(state: TaskState, items: RunItem[]): string {
  const name = items.find((i) => i.id === state.task)?.display ?? state.task;
  const port = state.url?.match(/:(\d+)(?:\/|$)/)?.[1];
  return port ? `${name} · :${port}` : name;
}
