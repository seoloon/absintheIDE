import { QWERTY, sameKeys, type Binding, type KeyLike, type Scope, type ShortcutId } from "./keymap.ts";

// The user's shortcuts (conception phase 3 §5): `<config>/keybindings.json`, `{ "palette": "Ctrl+Maj+K" }`, over
// `BINDINGS`; an empty combination disables the shortcut. Combinations are written with French or English names
// (« Maj » / « Shift », « Entrée » / « Enter »…); `[Code]` is a physical key (`KeyboardEvent.code`), for a character
// that needs AltGr on some layouts.

export type Combo = Pick<Binding, "key" | "code" | "display" | "mod" | "ctrl" | "shift" | "alt">;
/** `id` has the same keys as `with` (another command's name) where both can be pressed. */
export interface Conflict { id: ShortcutId; with: string }

/** Named keys: `KeyboardEvent.key` lowercased, the French name (written and shown), other accepted names. */
const NAMED: string[][] = [
  [" ", "Espace", "space"], ["enter", "Entrée", "return"], ["tab", "Tab"], ["escape", "Échap", "esc", "echap"],
  ["backspace", "Retour arrière", "retour"], ["delete", "Suppr", "del"], ["insert", "Inser", "ins"],
  ["home", "Début", "debut"], ["end", "Fin"], ["pageup", "Page préc.", "pgup"], ["pagedown", "Page suiv.", "pgdn"],
  ["arrowup", "Haut", "up"], ["arrowdown", "Bas", "down"], ["arrowleft", "Gauche", "left"], ["arrowright", "Droite", "right"],
];
const named = (name: string) => NAMED.find((n) => n.some((x) => x.toLowerCase() === name.toLowerCase()));

const charOf = (code: string) => QWERTY[code] ?? /^Digit(\d)$/.exec(code)?.[1] ?? /^Key([A-Z])$/.exec(code)?.[1].toLowerCase();

const ALTGR = "Ctrl+Alt est AltGr sous Windows (il tape @ # { [ | sur un clavier AZERTY) : choisissez une autre combinaison, par exemple Ctrl+Maj ou Maj+Alt";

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
    else return `« ${text} » : touche de modification inconnue « ${p} »`;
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
    c.display = n[1];
  } else if ([...main].length === 1) {
    c.key = main.toLowerCase();
  } else {
    return main ? `« ${text} » : touche inconnue « ${main} »` : `« ${text} » : il manque la touche`;
  }
  if (!isMac && (c.mod || c.ctrl) && c.alt) return `« ${text} » refusé : ${ALTGR}`;
  // Alone (or with Maj), a key that types, moves the cursor or closes a dialog would be taken from every field.
  if (!c.mod && !c.ctrl && !c.alt && !/^f\d+$/.test(c.key))
    return `« ${text} » : seule (ou avec Maj), cette touche ne servirait plus à écrire ni à se déplacer, ajoutez Ctrl ou Alt`;
  return c;
}

/** The keys as written in `keybindings.json` (French names; a physical key as `[Code]`). */
export function formatCombo(c: Combo, isMac: boolean): string {
  const key = c.code ? `[${c.code}]` : /^f\d+$/i.test(c.key) ? c.key.toUpperCase() : (named(c.key)?.[1] ?? c.key.toUpperCase());
  const mods = isMac ? [c.ctrl && "Ctrl", c.shift && "Maj", c.alt && "Alt", c.mod && "Cmd"] : [(c.mod || c.ctrl) && "Ctrl", c.shift && "Maj", c.alt && "Alt"];
  return [...mods, key].filter(Boolean).join("+");
}

/** A pressed combination as `keybindings.json` writes it: a letter by its character (AZERTY's A is QWERTY's Q key),
 * F-keys and named keys by name, any other character by its physical key (it may need AltGr on another layout).
 * `parseCombo` says whether it can be one (Ctrl+Alt off macOS). */
export function recordCombo(e: KeyLike, isMac: boolean): string {
  const k = e.key.toLowerCase();
  const n = named(e.key);
  const key = /^[a-z]$/.test(k) || /^f\d{1,2}$/.test(k) ? k.toUpperCase() : n ? n[1] : e.code ? `[${e.code}]` : e.key;
  const mods = isMac ? [e.ctrlKey && "Ctrl", e.shiftKey && "Maj", e.altKey && "Alt", e.metaKey && "Cmd"] : [e.ctrlKey && "Ctrl", e.shiftKey && "Maj", e.altKey && "Alt"];
  return [...mods, key].filter(Boolean).join("+");
}

/** CodeMirror's own keys the code editor keeps (`defaultKeymap`, `historyKeymap`, `searchKeymap`): a window or
 * editor shortcut on them takes them from the editor. `[name, keys, keys on macOS]`.
 * shortcut: the notable ones only (macOS's Emacs keys are left out); add a key here when CodeMirror's keymaps grow. */
const EDITOR_KEYS: [string, string, string?][] = [
  ["Supprimer la ligne", "Mod+Maj+K"], ["Sélectionner l’occurrence suivante", "Mod+D"], ["Sélectionner toutes les occurrences", "Mod+Maj+L"],
  ["Annuler", "Mod+Z"], ["Rétablir", "Mod+Y", "Mod+Maj+Z"], ["Annuler la sélection", "Mod+U"], ["Rétablir la sélection", "Alt+U", "Mod+Maj+U"],
  ["Sélectionner la ligne", "Alt+L", "Ctrl+L"], ["Sélectionner le bloc parent", "Mod+I"],
  ["Désindenter", "Mod+[BracketLeft]"], ["Indenter", "Mod+[BracketRight]"], ["Aller au crochet correspondant", "Mod+Maj+[Backslash]"],
  ["Déplacer la ligne vers le haut", "Alt+Haut"], ["Déplacer la ligne vers le bas", "Alt+Bas"],
  ["Copier la ligne vers le haut", "Maj+Alt+Haut"], ["Copier la ligne vers le bas", "Maj+Alt+Bas"],
  ["Mot précédent", "Mod+Gauche", "Alt+Gauche"], ["Mot suivant", "Mod+Droite", "Alt+Droite"],
  ["Supprimer le mot précédent", "Mod+Retour arrière", "Alt+Retour arrière"], ["Supprimer le mot suivant", "Mod+Suppr", "Alt+Suppr"],
  ["Début du document", "Mod+Début", "Mod+Haut"], ["Fin du document", "Mod+Fin", "Mod+Bas"], ["Mode tabulation", "Ctrl+M", "Maj+Alt+M"],
  ["Occurrence suivante", "F3"], ["Occurrence précédente", "Maj+F3"], ["Insérer une ligne vide", "Mod+Entrée"],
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
    if (!defaults.some((d) => d.id === id)) errors.push(`« ${id} » : aucune commande de ce nom`);
    else if (typeof text !== "string") errors.push(`« ${id} » : la combinaison s’écrit entre guillemets, par exemple "Ctrl+Maj+K"`);
    else if (!text.trim()) over.set(id, null);
    else {
      const c = parseCombo(text, isMac);
      const qwerty = typeof c !== "string" && Object.keys(QWERTY).find((k) => QWERTY[k] === c.key);
      if (typeof c === "string") errors.push(`« ${id} » : ${c}`);
      else if (typed && !c.code && !/^[a-z0-9]$/.test(c.key) && [...c.key].length === 1 && !typed.has(c.key))
        errors.push(`« ${id} » : « ${c.key} » demande Maj ou AltGr sur ce clavier, écrivez la touche physique${qwerty ? `, par exemple [${qwerty}]` : " entre crochets ([Digit1], [Slash]…)"}`);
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
      if (sameKeys(a, c, isMac)) conflicts.push({ id: a.id, with: `${name} (éditeur)` });
    }
  });
  return { bindings, conflicts, errors };
}
