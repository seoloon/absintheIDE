// The window's view of the Docker engine (conception phase 5 §2): the core detects it (`docker_open`, when the panel
// opens), keeps the snapshot from the engine's events (`dockerView`) and follows one container's log (`dockerLogs`).
// This store mirrors it. Nothing connects to Docker before the panel (or a `docker …` line) asks.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { onCore } from "../lib/core.ts";
import type { PanelInfo } from "../dock/types.ts";
import type { ComposeInfo, DockerView, LogLine, Stats, TerminalRequest } from "./dockerModel.ts";

export const docker = {
  open: () => invoke<DockerView>("docker_open"),
  hosts: () => invoke<{ current: string | null; connected: string[] }>("docker_hosts"),
  useHost: (host: string | null) => invoke<DockerView>("docker_use_host", { host }),
  act: (id: string, action: "start" | "stop" | "restart" | "remove", confirm: string | null = null, volumes = false) => invoke<void>("docker_act", { id, action, confirm, volumes }),
  logs: (id: string | null) => invoke<void>("docker_logs", { id }),
  stats: (ids: string[]) => invoke<Stats[]>("docker_stats", { ids }),
  inspect: (id: string) => invoke<unknown>("docker_inspect", { id }),
  startEngine: () => invoke<void>("docker_start_engine"),
  installCommand: () => invoke<string>("docker_install_command"),
  terminal: (window: string, request: TerminalRequest) => invoke<PanelInfo>("docker_terminal", { window, request }),
  composeInfo: (window: string) => invoke<ComposeInfo>("compose_info", { window }),
};

const LOG_CAP = 5000;
let view: DockerView | null = null;
let failure: string | null = null;
let logs: { container: string | null; lines: LogLine[] } = { container: null, lines: [] };
let stats: Record<string, Stats> = {};
const listeners = new Set<() => void>();
let current: { view: DockerView | null; failure: string | null; logs: typeof logs; stats: typeof stats } = { view, failure, logs, stats };
const publish = () => { current = { view, failure, logs, stats }; listeners.forEach((l) => l()); };
const subscribe = (l: () => void) => { listeners.add(l); return () => void listeners.delete(l); };
export const useDocker = () => useSyncExternalStore(subscribe, () => current);

/** Opens Docker for this window (detects the engine) and mirrors its events until the returned function is called. */
export function startDocker(windowLabel: string): () => void {
  const off = onCore(windowLabel, (e) => {
    if (e.type === "dockerView") { view = e.view as DockerView; failure = null; publish(); }
    else if (e.type === "dockerLogs" && e.container === logs.container) {
      logs = { container: logs.container, lines: [...logs.lines, ...(e.lines as LogLine[])].slice(-LOG_CAP) };
      publish();
    }
  });
  void off.then(() => reopen()).catch((e) => { failure = String(e); publish(); });
  return () => void off.then((f) => f());
}

/** « Réessayer »: detects the engine again (while nothing is watched). */
/** « Machine »: shows the Docker of an SSH host (`null`: this machine). */
export const switchHost = (host: string | null) => docker.useHost(host).then((v) => { view = v; failure = null; logs = { container: null, lines: [] }; publish(); }, (e) => { failure = String(e); publish(); });
export const reopen = () => docker.open().then((v) => { if (!view || view.state.kind !== "running") { view = v; failure = null; publish(); } }, (e) => { failure = String(e); publish(); });

/** Follows `id`'s log (`null`: stops); the lines shown start again from the container's last ones. */
export function followLogs(id: string | null) {
  logs = { container: id, lines: [] };
  publish();
  void docker.logs(id).catch((e) => { failure = String(e); publish(); });
}

export function setStats(list: Stats[]) {
  stats = Object.fromEntries(list.map((s) => [s.id, s]));
  publish();
}
