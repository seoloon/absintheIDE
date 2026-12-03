import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** User settings: stored by the core (settings.json), shared by every window. */
export type Theme = "dark" | "light" | "system";
export type Density = "comfortable" | "compact";
export interface Settings { theme: Theme; density: Density; inlayHints: boolean; clippyCheck: boolean }

let current: Settings = { theme: "dark", density: "comfortable", inlayHints: true, clippyCheck: false };
const listeners = new Set<() => void>();
const media = window.matchMedia("(prefers-color-scheme: light)");

function apply() {
  const root = document.documentElement;
  const light = current.theme === "light" || (current.theme === "system" && media.matches);
  if (light) root.dataset.theme = "light";
  else delete root.dataset.theme;
  root.dataset.density = current.density;
  listeners.forEach((l) => l());
}

export const settings = () => current;

export function subscribeSettings(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}

/** Saves a change; every window (this one included) applies it when the core broadcasts it. */
export async function updateSettings(patch: Partial<Settings>) {
  current = { ...current, ...patch };
  apply();
  await invoke("set_settings", { settings: current });
}

/** Call once at startup: loads the settings and follows changes from other windows and the OS. */
export async function installSettings() {
  apply();
  media.addEventListener("change", apply);
  await listen<{ type: string; settings?: Settings }>("core", (e) => {
    if (e.payload.type === "settingsChanged" && e.payload.settings) {
      current = e.payload.settings;
      apply();
    }
  });
  try {
    current = await invoke<Settings>("get_settings");
  } catch (e) {
    console.error("settings not loaded, defaults used", e);
  }
  apply();
}
