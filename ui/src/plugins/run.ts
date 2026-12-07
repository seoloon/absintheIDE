import { invoke } from "@tauri-apps/api/core";
import { Package } from "lucide-react";
import type { MenuEntry } from "@coresys/cscl-ui";
import { menuCommands, type Command, type Place } from "./contributions.ts";
import { contributions } from "./store.ts";

export interface RunContext { window: string; file?: string | null; selection?: string | null }
/** Fired with what a command answered (shown by `PluginHost`). */
export const OUTPUT = "absinthe:plugin-output";

export async function runPluginCommand(plugin: string, command: Command, context: RunContext): Promise<void> {
  const common = { window: context.window, plugin, file: context.file ?? null, selection: context.selection ?? null };
  try {
    if (command.terminal) return void (await invoke("plugin_run_terminal", { ...common, command: command.id }));
    const output = await invoke<string>("plugin_run_command", { ...common, command: command.id.slice(plugin.length + 1) });
    if (output) window.dispatchEvent(new CustomEvent(OUTPUT, { detail: { title: command.title, text: output } }));
  } catch (e) {
    window.dispatchEvent(new CustomEvent(OUTPUT, { detail: { title: command.title, text: String(e) } }));
  }
}

/** The plugins' group at the bottom of a context menu (empty when none). */
export function pluginMenu(place: Place, language: string | undefined, context: RunContext): MenuEntry[] {
  const found = menuCommands(contributions(), place, language);
  if (!found.length) return [];
  return [
    { type: "separator", key: "s-plugins" },
    ...found.map(({ plugin, item }): MenuEntry => ({ type: "item", icon: Package, key: `plugin.${item.id}`, label: item.title, onSelect: () => void runPluginCommand(plugin, item, context) })),
  ];
}

/** A file's language for `when = "language:<id>"`: the extension, except where the id differs from it. */
export function languageId(path: string): string {
  const ext = path.toLowerCase().split(".").pop() ?? "";
  const ids: Record<string, string> = { rs: "rust", ts: "typescript", tsx: "typescriptreact", js: "javascript", mjs: "javascript", cjs: "javascript", jsx: "javascriptreact", md: "markdown", py: "python", rb: "ruby", sh: "shellscript", yml: "yaml" };
  return ids[ext] ?? ext;
}
