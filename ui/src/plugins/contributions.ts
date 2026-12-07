// What the active plugins declare, as the interface reads it. Pure: tested without the app.
import { editorKeyName, parseCombo, type Combo } from "../workbench/keybindings.ts";
import { matchShortcut, sameKeys, type Binding, type ShortcutId } from "../workbench/keymap.ts";
import { tr } from "../lib/i18n.ts";

export interface Command { id: string; title: string; terminal: string[] | null; wasm: boolean }
export type Place = "editor" | "editor-tab" | "explorer" | "problems";
export interface Merged {
  themes: { id: string; label: string; kind: string; tokens: Record<string, string> }[];
  commands: { plugin: string; item: Command }[];
  keybindings: { plugin: string; item: { command: string; key: string } }[];
  menus: { plugin: string; item: { where: Place; command: string; when: string | null } }[];
  panels: { plugin: string; item: { id: string; title: string; entry: string } }[];
  snippets: { plugin: string; language: string; prefix: string; body: string; description: string }[];
  highlights: { mode: string; extensions: string[] }[];
  problems: { plugin: string; message: string }[];
}
export const EMPTY: Merged = { themes: [], commands: [], keybindings: [], menus: [], panels: [], snippets: [], highlights: [], problems: [] };

/** The only shortcuts a panel may ask for: moving around. A page must never be able to run, debug or open a shell. */
const FROM_PANEL: ShortcutId[] = ["palette", "quickOpen", "commands", "closeTab", "nextTab", "prevTab", "settings", "searchPanel", "gitPanel", "problems"];

/** What a panel's key message stands for, rebuilt field by field. */
export function panelShortcut(value: unknown, isMac: boolean): ShortcutId | null {
  const k = (value ?? {}) as Record<string, unknown>;
  const id = matchShortcut({ key: String(k.key), code: String(k.code), ctrlKey: k.ctrlKey === true, metaKey: k.metaKey === true, shiftKey: k.shiftKey === true, altKey: k.altKey === true }, isMac);
  return id && FROM_PANEL.includes(id) ? id : null;
}

export interface PluginBinding { plugin: string; command: string; combo: Combo }

/** The plugins' shortcuts that can be used: a built-in one always wins, then the first plugin; the user's
 * `keybindings.json` (`"plugin.<command>"`) moves or disables one. */
export function pluginBindings(merged: Merged, builtin: Binding[], user: Record<string, unknown>, isMac: boolean): { bindings: PluginBinding[]; problems: string[] } {
  const bindings: PluginBinding[] = [];
  const problems: string[] = [];
  for (const { plugin, item } of merged.keybindings) {
    const own = user[`plugin.${item.command}`];
    if (own === "") continue;
    const combo = parseCombo(typeof own === "string" ? own : item.key, isMac);
    if (typeof combo === "string") {
      problems.push(`${item.command} : ${combo}`);
      continue;
    }
    const taken = builtin.find((b) => sameKeys(b, combo, isMac))?.label ?? editorKeyName(combo, isMac) ?? bindings.find((b) => sameKeys(b.combo, combo, isMac))?.command;
    if (taken) problems.push(tr("contributions.is_already_taken_by", { command: item.command, key: item.key, taken }));
    else bindings.push({ plugin, command: item.command, combo });
  }
  return { bindings, problems };
}

/** The commands a context menu shows, for a file of `language` (the LSP id, or its extension). */
export function menuCommands(merged: Merged, place: Place, language: string | undefined): { plugin: string; item: Command }[] {
  return merged.menus
    .filter((m) => m.item.where === place && (!m.item.when || m.item.when === `language:${language}`))
    .flatMap((m) => merged.commands.filter((c) => c.item.id === m.item.command));
}

/** VS Code's `$1` and `$0` as CodeMirror's `${1}` and `${}` (its last field). */
export const snippetBody = (body: string): string => body.replace(/\$\{0(:[^}]*)?\}|\$0/g, "${}").replace(/\$(\d+)/g, "${$1}");

interface Doc { lines: number; length: number; line: (n: number) => { from: number; to: number } }
export interface Edit { startLine: number; startCharacter: number; endLine: number; endCharacter: number; text: string }

export function toChanges(doc: Doc, edits: Edit[]): { from: number; to: number; insert: string }[] {
  const at = (line: number, character: number) => {
    if (line >= doc.lines) return doc.length;
    const l = doc.line(line + 1);
    return Math.min(l.from + character, l.to);
  };
  return edits.map((e) => {
    const from = at(e.startLine, e.startCharacter);
    return { from, to: Math.max(from, at(e.endLine, e.endCharacter)), insert: e.text };
  });
}
