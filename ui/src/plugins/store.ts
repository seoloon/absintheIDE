import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { snippetCompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { EMPTY, snippetBody, type Merged } from "./contributions.ts";
import { tr } from "../lib/i18n.ts";

/** What the active plugins declare in this window; read again after any change, in every window. */
let current: Merged = EMPTY;
let label: string | null = null;
const listeners = new Set<() => void>();

export const contributions = () => current;
export function subscribeContributions(l: () => void): () => void {
  listeners.add(l);
  return () => void listeners.delete(l);
}

export async function reloadContributions(window: string | null = label): Promise<void> {
  label = window;
  current = await invoke<Merged>("plugins_merged", { window }).catch(() => EMPTY);
  for (const l of listeners) l();
}

/** Called once by the window. */
export function watchContributions(window: string): () => void {
  void reloadContributions(window);
  const off = listen("plugins-changed", () => void reloadContributions());
  return () => void off.then((f) => f());
}

/** The snippets of `language`, offered with the server's completions. */
export function snippetSource(language: string) {
  return (context: CompletionContext): CompletionResult | null => {
    const word = context.matchBefore(/[\w-]+/);
    if (!word && !context.explicit) return null;
    const found = current.snippets.filter((s) => s.language === language);
    if (!found.length) return null;
    return {
      from: word?.from ?? context.pos,
      options: found.map((s) => snippetCompletion(snippetBody(s.body), { label: s.prefix, detail: s.description, info: tr("store.snippet", { plugin: s.plugin }), type: "text" })),
    };
  };
}
