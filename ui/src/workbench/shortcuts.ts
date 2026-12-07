import { useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { BINDINGS, bindingsVersion, isMac, matchShortcut, setEffectiveBindings, shortcutLabel, subscribeBindings, type ShortcutId } from "./keymap";
import { effectiveBindings, type Conflict } from "./keybindings";
import { tr } from "../lib/i18n.ts";

type LayoutMap = ReadonlyMap<string, string>;
let layout: LayoutMap | undefined;
// Chromium (WebView2) tells which character each physical key types; WebKit does not (labels fall back).
const layoutReady: Promise<void> =
  (navigator as Navigator & { keyboard?: { getLayoutMap?: () => Promise<LayoutMap> } }).keyboard?.getLayoutMap?.()
    .then((m) => { layout = m; }, () => {}) ?? Promise.resolve();

/** Shortcut labels for this platform and keyboard layout ("Ctrl+²" on AZERTY), following the user's changes. */
export function useShortcutLabel(): (id: ShortcutId) => string {
  const [, rerender] = useState(0);
  useEffect(() => {
    if (!layout) void layoutReady.then(() => rerender(1));
  }, []);
  useSyncExternalStore(subscribeBindings, bindingsVersion);
  return (id) => shortcutLabel(id, isMac, layout);
}

/** The keyboard layout's map (physical key → character), once known. */
export const keyboardLayout = () => layout;

/** Window-wide shortcuts (capture phase, before focused widgets): `handler` gets every recognised one. */
export function bindShortcuts(handler: (id: ShortcutId, e: KeyboardEvent) => void): () => void {
  const onKey = (e: KeyboardEvent) => {
    const id = matchShortcut(e, isMac);
    if (id) handler(id, e);
  };
  window.addEventListener("keydown", onKey, true);
  return () => window.removeEventListener("keydown", onKey, true);
}

// ---- The user's keybindings.json (core: `get_keybindings`, `keybindingsChanged`) ----

export interface Keybindings {
  /** The file as read (shortcut id → combination; `""`: disabled). */
  user: Record<string, unknown>;
  conflicts: Conflict[];
  /** Why the file, or some of its entries, were ignored (shown in « Sortie »). */
  error: string | null;
  /** The file itself could not be read: the defaults are used and nothing writes it until the user fixes it. */
  unreadable: boolean;
  path: string;
}
let state: Keybindings = { user: {}, conflicts: [], error: null, unreadable: false, path: "keybindings.json" };
const watchers = new Set<() => void>();

function apply(user: Record<string, unknown>, fileError: string | null) {
  const r = effectiveBindings(BINDINGS, user, isMac, layout);
  const errors = r.errors.length ? tr("shortcuts.ignored_entries", { path: state.path, value: r.errors.map((e) => `- ${e}`).join("\n") }) : null;
  state = { ...state, user, conflicts: r.conflicts, unreadable: Boolean(fileError), error: [fileError, errors].filter(Boolean).join("\n\n") || null };
  setEffectiveBindings(r.bindings);
  for (const w of watchers) w();
}

/** The user's shortcuts, their conflicts and errors, kept up to date. */
/** The user's file as last applied. */
export const userKeybindings = () => state.user;

export function useKeybindings(): Keybindings {
  return useSyncExternalStore((l) => { watchers.add(l); return () => void watchers.delete(l); }, () => state);
}

/** Reads `keybindings.json` again and applies it. */
async function reload() {
  const k = await invoke<{ bindings: Record<string, unknown>; error: string | null; path: string }>("get_keybindings");
  state = { ...state, path: k.path };
  apply(k.bindings, k.error);
}

/** Writes `user` as `keybindings.json` (every window applies it). Never over a file that could not be read (the
 * user's entries would be lost): the core refuses too. A failed write: the file is read again (what is in use stays
 * what is on disk). */
export async function saveKeybindings(user: Record<string, unknown>): Promise<void> {
  if (state.unreadable) throw new Error(tr("shortcuts.is_invalid_fix_it_first", { path: state.path }));
  apply(user, null);
  try {
    await invoke("set_keybindings", { bindings: user });
  } catch (e) {
    await reload().catch(() => {});
    throw e;
  }
}

/** Call once at startup: loads the user's shortcuts (once the keyboard layout is known) and follows the file. */
export async function installKeybindings() {
  await listen<{ type: string; bindings?: Record<string, unknown>; error?: string | null }>("core", (e) => {
    if (e.payload.type === "keybindingsChanged" && e.payload.bindings) apply(e.payload.bindings, e.payload.error ?? null);
  });
  await layoutReady;
  await reload().catch((e) => console.error("keybindings not loaded, defaults used", e));
}
