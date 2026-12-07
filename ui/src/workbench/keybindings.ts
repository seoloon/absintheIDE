import { QWERTY, sameKeys, type Binding, type KeyLike, type Scope, type ShortcutId } from "./keymap.ts";
import { tr, language } from "../lib/i18n.ts";

// The user's shortcuts (conception phase 3 §5): `<config>/keybindings.json`, `{ "palette": "Ctrl+Maj+K" }`, over
// `BINDINGS`; an empty combination disables the shortcut. Combinations are written with French or English names
// (« Maj » / « Shift », « Entrée » / « Enter »…); `[Code]` is a physical key (`KeyboardEvent.code`), for a character
// that needs AltGr on some layouts.

export type Combo = Pick<Binding, "key" | "code" | "display" | "mod" | "ctrl" | "shift" | "alt">;
/** `id` has the same keys as `with` (another command's name) where both can be pressed. */
export interface Conflict { id: ShortcutId; with: string }

/** Named keys: `KeyboardEvent.key` lowercased, the English and French names (written and shown), other accepted names. */
const NAMED: string[][] = [
  [" ", "Space", "Espace"], ["enter", "Enter", "Entrée", "return"], ["tab", "Tab", "Tab"], ["escape", "Esc", "Échap", "echap"],
  ["backspace", "Backspace", "Retour arrière", "retour"], ["delete", "Del", "Suppr"], ["insert", "Ins", "Inser", "insert"],
  ["home", "Home", "Début", "debut"], ["end", "End", "Fin"], ["pageup", "Page Up", "Page préc.", "pgup"], ["pagedown", "Page Down", "Page suiv.", "pgdn"],
  ["arrowup", "Up", "Haut"], ["arrowdown", "Down", "Bas"], ["arrowleft", "Left", "Gauche"], ["arrowright", "Right", "Droite"],
];
const nameOf = (n: string[]) => n[language === "fr" ? 2 : 1];
const named = (name: string) => NAMED.find((n) => n.some((x) => x.toLowerCase() === name.toLowerCase()));

const charOf = (code: string) => QWERTY[code] ?? /^Digit(\d)$/.exec(code)?.[1] ?? /^Key([A-Z])$/.exec(code)?.[1].toLowerCase();

const ALTGR = tr("keybindings.ctrl_alt_is_altgr_on");

/** `"Ctrl+Maj+K"` → its keys, or why it cannot be one (French). Off macOS, Ctrl is the « mod » key (Cmd on macOS). */
export function parseCombo(text: string, isMac: boolean): Combo | string {
  const parts = text.split("+").map((p) => p.trim());
  const main = parts.pop() ?? "";
  const c: Combo = { key: "" };
  for (const p of parts) {
    const m = p.toLowerCase();
    if (["ctrl", "control", "ctl"].includes(m)) c[isMac ? "ctrl" : "mod"] = true;
    else if (["cmd", "command", "mod", "meta", "⌘"].includes(m)) c.mod = true;
    else if (["maj", "shift"].includes(m)) c.shift = true;
    else if (["alt", "option", "opt"].includes(m)) c.alt = true;
    else return tr("keybindings.unknown_modifier_key", { text, p });
  }
  const n = named(main);
  if (/^\[[A-Za-z0-9]+\]$/.test(main)) {
    c.code = main.slice(1, -1);
    const ch = charOf(c.code);
    c.key = ch ?? c.code.toLowerCase();
    if (!ch) c.display = c.code;
  } else if (/^f([1-9]|1\d|2[0-4])$/i.test(main)) {
    c.key = main.toLowerCase();
    c.display = main.toUpperCase();
  } else if (n) {
    c.key = n[0];
    c.display = nameOf(n);
  } else if ([...main].length === 1) {
    c.key = main.toLowerCase();
  } else {
    return main ? tr("keybindings.unknown_key", { text, main }) : tr("keybindings.the_key_is_missing", { text });
  }
  if (!isMac && (c.mod || c.ctrl) && c.alt) return tr("keybindings.refused", { text, ALTGR });
  // Alone (or with Maj), a key that types, moves the cursor or closes a dialog would be taken from every field.
  if (!c.mod && !c.ctrl && !c.alt && !/^f\d+$/.test(c.key))
    return tr("keybindings.alone_or_with_shift_this", { text });
  return c;
}

/** The keys as written in `keybindings.json` (French names; a physical key as `[Code]`). */
export function formatCombo(c: Combo, isMac: boolean): string {
  const key = c.code ? `[${c.code}]` : /^f\d+$/i.test(c.key) ? c.key.toUpperCase() : (named(c.key) ? nameOf(named(c.key)!) : c.key.toUpperCase());
  const mods = isMac ? [c.ctrl && "Ctrl", c.shift && tr("keys.shift"), c.alt && "Alt", c.mod && "Cmd"] : [(c.mod || c.ctrl) && "Ctrl", c.shift && tr("keys.shift"), c.alt && "Alt"];
  return [...mods, key].filter(Boolean).join("+");
}

/** A pressed combination as `keybindings.json` writes it: a letter by its character (AZERTY's A is QWERTY's Q key),
 * F-keys and named keys by name, any other character by its physical key (it may need AltGr on another layout).
 * `parseCombo` says whether it can be one (Ctrl+Alt off macOS). */
export function recordCombo(e: KeyLike, isMac: boolean): string {
  const k = e.key.toLowerCase();
  const n = named(e.key);
  const key = /^[a-z]$/.test(k) || /^f\d{1,2}$/.test(k) ? k.toUpperCase() : n ? nameOf(n) : e.code ? `[${e.code}]` : e.key;
  const mods = isMac ? [e.ctrlKey && "Ctrl", e.shiftKey && tr("keys.shift"), e.altKey && "Alt", e.metaKey && "Cmd"] : [e.ctrlKey && "Ctrl", e.shiftKey && tr("keys.shift"), e.altKey && "Alt"];
  return [...mods, key].filter(Boolean).join("+");
}

/** CodeMirror's own keys the code editor keeps (`defaultKeymap`, `historyKeymap`, `searchKeymap`): a window or
 * editor shortcut on them takes them from the editor. `[name, keys, keys on macOS]`.
 * shortcut: the notable ones only (macOS's Emacs keys are left out); add a key here when CodeMirror's keymaps grow. */
const EDITOR_KEYS: [string, string, string?][] = [
  [tr("keybindings.delete_line"), "Mod+Maj+K"], [tr("keybindings.select_next_occurrence"), "Mod+D"], [tr("keybindings.select_all_occurrences"), "Mod+Maj+L"],
  [tr("keybindings.undo"), "Mod+Z"], [tr("keybindings.redo"), "Mod+Y", "Mod+Maj+Z"], [tr("keybindings.undo_selection"), "Mod+U"], [tr("keybindings.redo_selection"), "Alt+U", "Mod+Maj+U"],
  [tr("keybindings.select_line"), "Alt+L", "Ctrl+L"], [tr("keybindings.select_parent_block"), "Mod+I"],
  [tr("keybindings.outdent"), "Mod+[BracketLeft]"], [tr("keybindings.indent"), "Mod+[BracketRight]"], [tr("keybindings.go_to_matching_bracket"), "Mod+Maj+[Backslash]"],
  [tr("keybindings.move_line_up"), "Alt+Haut"], [tr("keybindings.move_line_down"), "Alt+Bas"],
  [tr("keybindings.copy_line_up"), "Maj+Alt+Haut"], [tr("keybindings.copy_line_down"), "Maj+Alt+Bas"],
  [tr("keybindings.previous_word"), "Mod+Gauche", "Alt+Gauche"], [tr("keybindings.next_word"), "Mod+Droite", "Alt+Droite"],
  [tr("keybindings.delete_previous_word"), "Mod+Retour arrière", "Alt+Retour arrière"], [tr("keybindings.delete_next_word"), "Mod+Suppr", "Alt+Suppr"],
  [tr("keybindings.document_start"), "Mod+Début", "Mod+Haut"], [tr("keybindings.document_end"), "Mod+Fin", "Mod+Bas"], [tr("keybindings.tab_focus_mode"), "Ctrl+M", "Maj+Alt+M"],
  [tr("keybindings.next_occurrence"), "F3"], [tr("keybindings.previous_occurrence"), "Maj+F3"], [tr("keybindings.insert_blank_line"), "Mod+Entrée"],
];
/** CodeMirror's command on those keys, if it has one. */
export function editorKeyName(keys: Combo, isMac: boolean): string | undefined {
  return EDITOR_KEYS.find(([, text, mac]) => {
    const c = parseCombo((isMac && mac) || text, isMac);
    return typeof c !== "string" && sameKeys(c, keys, isMac);
  })?.[0];
}

/** Editor bindings of fields, not of the code editor: CodeMirror's keys are no conflict for them. The SQL console's run
 * keys are on purpose (its editor takes Ctrl+Entrée from « Insérer une ligne vide »). */
const FIELDS: ShortcutId[] = ["commit", "searchCase", "searchWord", "searchRegex", "sqlRun", "sqlRunAll"];

/** Window shortcuts come before everything; the editor and a terminal never have the focus together. */
const overlap = (a: Scope = "window", b: Scope = "window") => a === b || a === "window" || b === "window";

/** The bindings in use: `defaults` with the user's `keybindings.json` (`user`, as read: anything may be in it),
 * the conflicts among them (and with CodeMirror's keys), and why entries were ignored (French). `layout` (physical
 * key → character typed without Maj): a character written in the file that this keyboard types only with Maj or AltGr
 * could never be pressed as written, it is refused with its physical key to write instead. */
export function effectiveBindings(defaults: Binding[], user: Record<string, unknown>, isMac: boolean, layout?: ReadonlyMap<string, string>): { bindings: Binding[]; conflicts: Conflict[]; errors: string[] } {
  const typed = layout && new Set(layout.values());
  const errors: string[] = [];
  const over = new Map<string, Combo | null>();
  for (const [id, text] of Object.entries(user)) {
    if (id.startsWith("plugin.")) continue; // a plugin's shortcut: read by `pluginBindings`
    if (!defaults.some((d) => d.id === id)) errors.push(tr("keybindings.no_command_with_this_name", { id }));
    else if (typeof text !== "string") errors.push(tr("keybindings.write_the_combination_in_quotes", { id }));
    else if (!text.trim()) over.set(id, null);
    else {
      const c = parseCombo(text, isMac);
      const qwerty = typeof c !== "string" && Object.keys(QWERTY).find((k) => QWERTY[k] === c.key);
      if (typeof c === "string") errors.push(`« ${id} » : ${c}`);
      else if (typed && !c.code && !/^[a-z0-9]$/.test(c.key) && [...c.key].length === 1 && !typed.has(c.key))
        errors.push(tr("keybindings.needs_shift_or_altgr_on", { id, key: c.key, value: qwerty ? tr("keybindings.for_example", { qwerty }) : tr("keybindings.in_brackets_digit1_slash") }));
      else over.set(id, c);
    }
  }
  const bindings = defaults.flatMap((d): Binding[] => {
    if (!over.has(d.id)) return [d];
    const c = over.get(d.id);
    return c ? [{ id: d.id, label: d.label, scope: d.scope, ...c }] : [];
  });
  const conflicts: Conflict[] = [];
  bindings.forEach((a, i) => {
    for (const b of bindings.slice(i + 1)) {
      if (overlap(a.scope, b.scope) && sameKeys(a, b, isMac)) conflicts.push({ id: a.id, with: b.label }, { id: b.id, with: a.label });
    }
    if (a.scope === "terminal" || FIELDS.includes(a.id)) return;
    for (const [name, keys, mac] of EDITOR_KEYS) {
      const c = parseCombo((isMac && mac) || keys, isMac) as Combo;
      if (sameKeys(a, c, isMac)) conflicts.push({ id: a.id, with: tr("keybindings.editor", { name }) });
    }
  });
  return { bindings, conflicts, errors };
}
