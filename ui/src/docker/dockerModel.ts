import { language } from "../lib/i18n.ts";
// What the Docker panel shows, and the pure functions that shape it (kept apart from the store: no Tauri here).
export interface DockerPort { private: number; public: number | null; ip: string | null }
export interface DockerContainer {
  id: string; name: string; image: string; state: string; status: string; ports: DockerPort[];
  labels: Record<string, string>; compose: [string, string] | null; created: number;
}
export interface DockerSnapshot {
  containers: DockerContainer[];
  images: { id: string; tags: string[]; size: number; created: number; containers: number }[];
  volumes: { name: string; driver: string; mountpoint: string; labels: Record<string, string> }[];
  networks: { id: string; name: string; driver: string; scope: string }[];
}
export type DockerState =
  | { kind: "running"; version: string; context: string | null; endpoint: string }
  | { kind: "stopped"; app: { program: string; args: string[] } | null }
  | { kind: "notInstalled" }
  | { kind: "cliMissing"; endpoint: string }
  | { kind: "error"; message: string };
export interface DockerView { state: DockerState; snapshot: DockerSnapshot | null }
export interface LogLine { ts: string; stream: "out" | "err"; text: string }
export interface Stats { id: string; cpuPercent: number; memBytes: number }
export interface ComposeInfo { file: string | null; project: string; hash: string; approved: boolean; services: { name: string; image: string | null }[] }
export type TerminalRequest =
  | { kind: "install" } | { kind: "exec"; id: string } | { kind: "pull"; image: string }
  | { kind: "compose"; action: "up" | "stop" | "restart" | "down" | "downVolumes" | "logs"; services: string[]; approved: string | null };

/** The engine's containers by Compose project, then the others. A project's services that are defined but not created
 * come last, greyed (`missing`). `running`: containers in the `running` state. */
export interface Group { project: string | null; containers: DockerContainer[]; missing: string[]; running: number; total: number }
export function groupContainers(containers: DockerContainer[], defined?: { project: string; services: string[] }): Group[] {
  const projects = new Map<string, DockerContainer[]>();
  const other: DockerContainer[] = [];
  for (const c of containers) {
    if (c.compose) projects.set(c.compose[0], [...(projects.get(c.compose[0]) ?? []), c]);
    else other.push(c);
  }
  if (defined && !projects.has(defined.project) && defined.services.length) projects.set(defined.project, []);
  const make = (project: string | null, list: DockerContainer[]): Group => {
    const made = new Set(list.map((c) => c.compose?.[1]));
    const missing = project !== null && defined?.project === project ? defined.services.filter((s) => !made.has(s)) : [];
    const running = list.filter((c) => c.state === "running").length;
    return { project, containers: list, missing, running, total: list.length + missing.length };
  };
  const groups = [...projects].sort(([a], [b]) => a.localeCompare(b)).map(([p, l]) => make(p, l));
  return other.length ? [...groups, make(null, other)] : groups;
}

/** `5432 → 54320` for a published port, `6379` for one that is not. */
export const portText = (p: DockerPort) => (p.public ? `${p.private} → ${p.public}` : String(p.private));

/** The first line of a container's second line: `postgres:17 · 5432 → 54320` (a port once, IPv4 and IPv6 alike). */
export function subtitle(c: DockerContainer): string {
  const ports = [...new Set(c.ports.map(portText))];
  return [c.image, ...ports].join(" · ");
}

/** ANSI colour and cursor sequences removed from a log line (shortcut: not rendered, stripped). */
// eslint-disable-next-line no-control-regex
export const stripAnsi = (s: string) => s.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, "");

/** `HH:MM:SS` of an engine timestamp (`2026-12-06T14:31:02.123456789Z`), in the local zone. */
export function logTime(ts: string): string {
  const d = new Date(ts.replace(/(\.\d{3})\d*/, "$1"));
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString(language, { hour12: false });
}

