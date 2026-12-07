import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { followLanguage, tr } from "./i18n.ts";

/** User settings: stored by the core (settings.json), shared by every window. */
export type Theme = "dark" | "light" | "system";
export type UpdateChannel = "stable" | "beta";
/** « Taille de l'interface »: the zoom factors offered. */
export const UI_SCALES = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2] as const;
/** `formatOnSave`: the `FORMAT_LANGUAGES` formatted before saving. */
/** `gitPath`: the `git` to run (`null`: the PATH's, then the IDE's MinGit); `gitFetchMinutes`: 0 = never. */
/** `terminalShell`: the program of new terminals (`null`: the default one); `terminalSuggestions`: the terminals' menu. */
export interface Settings {
  /** `system`, or a language of `LANGUAGES`. */
  language: string;
  theme: Theme; pluginTheme: string | null; uiScale: number; inlayHints: boolean; clippyCheck: boolean; formatOnSave: string[];
  gitPath: string | null; gitFetchMinutes: number; gitForceWithLease: boolean;
  shellIntegration: boolean; terminalShell: string | null; terminalSuggestions: boolean;
  updateChannel: UpdateChannel; updateAutoCheck: boolean;
  logLevel: "error" | "warn" | "info" | "debug";
  /** « Agent par défaut »: the agent « Corriger avec l'agent » starts (`null`: the first installed). */
  defaultAgent: string | null;
}

let current: Settings = {
  language: "system", theme: "dark", pluginTheme: null, uiScale: 1, inlayHints: true, clippyCheck: false, formatOnSave: [], gitPath: null, gitFetchMinutes: 0, gitForceWithLease: false,
  shellIntegration: true, terminalShell: null, terminalSuggestions: true, updateChannel: "stable", updateAutoCheck: true, defaultAgent: null, logLevel: "info",
};

/** « Formater à l'enregistrement », by language: the files of each. */
export const FORMAT_LANGUAGES = [
  { id: "rust", label: "Rust", extensions: ["rs"] },
  { id: "typescript", label: tr("settings.typescript_and_javascript"), extensions: ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"] },
  { id: "css", label: tr("settings.css_and_scss"), extensions: ["css", "scss"] },
  { id: "html", label: "HTML", extensions: ["html", "htm"] },
  { id: "json", label: "JSON", extensions: ["json", "jsonc"] },
  { id: "toml", label: "TOML", extensions: ["toml"] },
  { id: "slint", label: "Slint", extensions: ["slint"] },
];

/** Whether `path` is formatted before it is saved. */
export function formatsOnSave(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  const lang = FORMAT_LANGUAGES.find((l) => l.extensions.includes(ext));
  return !!lang && current.formatOnSave.includes(lang.id);
}
const listeners = new Set<() => void>();
const media = window.matchMedia("(prefers-color-scheme: light)");

/** The variables a plugin theme set, to take back when it changes. */
let themed: string[] = [];
async function applyPluginTheme(id: string | null) {
  const root = document.documentElement;
  const theme = id ? (await invoke<{ themes: { id: string; tokens: Record<string, string> }[] }>("plugins_merged", { window: null }).catch(() => null))?.themes.find((t) => t.id === id) : null;
  for (const name of themed) root.style.removeProperty(name);
  themed = Object.keys(theme?.tokens ?? {});
  // Names and values were checked by the core: CSS variables holding colors, nothing else.
  for (const name of themed) root.style.setProperty(name, theme!.tokens[name]);
}

// A plugin disabled or removed takes its theme with it.
if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) void listen("plugins-changed", () => void applyPluginTheme(current.pluginTheme));

function apply() {
  const root = document.documentElement;
  void applyPluginTheme(current.pluginTheme);
  const light = current.theme === "light" || (current.theme === "system" && media.matches);
  if (light) root.dataset.theme = "light";
  else delete root.dataset.theme;
  // The whole interface, popovers and dock included: the webview's own zoom (the same on every system).
  try {
    void getCurrentWebview().setZoom(Math.min(2, Math.max(0.5, current.uiScale || 1))).catch(() => {});
  } catch {
    // Outside Tauri (a test, a browser): nothing to zoom.
  }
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
      followLanguage(current.language);
      apply();
    }
  });
  try {
    current = await invoke<Settings>("get_settings");
    followLanguage(current.language);
  } catch (e) {
    console.error("settings not loaded, defaults used", e);
  }
  apply();
}
