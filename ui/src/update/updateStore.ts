import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";

/** The IDE's update state, held by the core (`src-tauri/src/update.rs`) and broadcast as the `update` event. */
export type UpdateSnapshot = { current: string; lastCheck: number | null } & (
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "available"; version: string; notes: string | null }
  | { kind: "downloading"; version: string; done: number; total: number | null }
  | { kind: "ready"; version: string }
  | { kind: "installing"; version: string }
  | { kind: "incomplete"; version: string }
  | { kind: "error"; message: string }
);

let snap: UpdateSnapshot | null = null;
const listeners = new Set<() => void>();
let started = false;

function start() {
  started = true;
  const set = (s: UpdateSnapshot) => { snap = s; listeners.forEach((l) => l()); };
  void listen<UpdateSnapshot>("update", (e) => set(e.payload));
  void invoke<UpdateSnapshot>("update_state").then((s) => snap ?? set(s), () => {});
}

function subscribe(l: () => void) {
  if (!started) start();
  listeners.add(l);
  return () => void listeners.delete(l);
}

export const useUpdate = () => useSyncExternalStore(subscribe, () => snap);

export const updateCore = {
  check: () => invoke<void>("update_check"),
  download: () => invoke<void>("update_download"),
  /** What closing would lose (nothing was done), or `[]` when the installer starts. */
  install: (force: boolean) => invoke<string[]>("update_install", { force }),
  atNextStart: () => invoke<void>("update_at_next_start"),
};
