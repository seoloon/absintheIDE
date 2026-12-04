import { useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Prec, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { BINDINGS, bindingsVersion, isMac, matchShortcut, setEffectiveBindings, shortcutLabel, subscribeBindings, type ShortcutId } from "./keymap";
import { effectiveBindings, type Conflict } from "./keybindings";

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

/** Editor shortcuts run by a code editor: matched at each key against the bindings in use (a change in « Réglages »
 * applies at once), before CodeMirror's own keymaps. A matched key is always taken, even when its command does
 * nothing there (Ctrl+Espace never types a space). */
export function editorShortcuts(commands: Partial<Record<ShortcutId, (view: EditorView) => unknown>>): Extension {
  return Prec.high(EditorView.domEventHandlers({
    keydown: (e, view) => {
      const id = matchShortcut(e, isMac, "editor");
      const run = id && commands[id];
      if (!run) return false;
      e.preventDefault();
      run(view);
      return true;
    },
  }));
}

// ---- The user's keybindings.json (core: `get_keybindings`, `keybindingsChanged`) ----

export interface Keybindings {
  /** The file as read (shortcut id → combination; `""`: disabled). */
  user: Record<string, unknown>;
  conflicts: Conflict[];
  /** Why the file, or some of its entries, were ignored (shown in « Sortie »). */
  error: string | null;
  path: string;
}
let state: Keybindings = { user: {}, conflicts: [], error: null, path: "keybindings.json" };
const watchers = new Set<() => void>();

function apply(user: Record<string, unknown>, fileError: string | null) {
  const r = effectiveBindings(BINDINGS, user, isMac);
  const errors = r.errors.length ? `${state.path}, entrées ignorées :\n${r.errors.map((e) => `- ${e}`).join("\n")}` : null;
  state = { ...state, user, conflicts: r.conflicts, error: [fileError, errors].filter(Boolean).join("\n\n") || null };
  setEffectiveBindings(r.bindings);
  for (const w of watchers) w();
}

/** The user's shortcuts, their conflicts and errors, kept up to date. */
export function useKeybindings(): Keybindings {
  return useSyncExternalStore((l) => { watchers.add(l); return () => void watchers.delete(l); }, () => state);
}

/** Writes `user` as `keybindings.json` (every window applies it). */
export async function saveKeybindings(user: Record<string, unknown>): Promise<void> {
  apply(user, null);
  await invoke("set_keybindings", { bindings: user });
}

/** Call once at startup: loads the user's shortcuts and follows the file. */
export async function installKeybindings() {
  await listen<{ type: string; bindings?: Record<string, unknown>; error?: string | null }>("core", (e) => {
    if (e.payload.type === "keybindingsChanged" && e.payload.bindings) apply(e.payload.bindings, e.payload.error ?? null);
  });
  try {
    const k = await invoke<{ bindings: Record<string, unknown>; error: string | null; path: string }>("get_keybindings");
    state = { ...state, path: k.path };
    apply(k.bindings, k.error);
  } catch (e) {
    console.error("keybindings not loaded, defaults used", e);
  }
}
