/** Default shortcuts (`Mod` = Cmd on macOS, Ctrl elsewhere), the single source of the default combinations; the
 * user's `keybindings.json` changes them (`keybindings.ts`). Matching, tooltips, menus and « Réglages › Raccourcis »
 * all read the bindings in use (`effectiveBindings`). */
export type ShortcutId = "help" | "pluginsPanel" | "save" | "closeTab" | "nextTab" | "prevTab" | "newTerminal" | "newWindow" | "openProject" | "find" | "settings" | "preview" | "problems" | "cargoBuild"
  | "completion" | "signature" | "definition" | "references" | "format" | "rename" | "quickFix"
  | "cut" | "copy" | "paste" | "selectAll" | "toggleComment"
  | "debugStart" | "debugRun" | "debugStop" | "debugPause" | "stepOver" | "stepInto" | "stepOut" | "toggleBreakpoint"
  | "gitPanel" | "gitHistory" | "commit" | "nextChange" | "prevChange"
  | "runTask" | "stopTask"
  | "searchPanel" | "searchCase" | "searchWord" | "searchRegex" | "depsPanel" | "dockerPanel" | "dbPanel"
  | "palette" | "quickOpen" | "commands" | "goToLine"
  | "terminalSuggest" | "sqlRun" | "sqlRunAll"
  | "agentsDashboard" | "askAgent";

export interface KeyLike { key: string; code?: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }

/** Where a shortcut is matched: the whole window (before any focused widget), the focused code editor or field
 * (search, commit message, diff), or the focused terminal. */
export type Scope = "window" | "editor" | "terminal" | "sql";

/** `key`: the character (follows the keyboard layout), lowercase. `code`: the physical key, for keys whose
 * character needs AltGr on some layouts. `display`: how the key is written when it is not its own label.
 * `scope`: `"window"` when absent. */
export interface Binding { id: ShortcutId; label: string; key: string; code?: string; display?: string; mod?: boolean; ctrl?: boolean; shift?: boolean; alt?: boolean; scope?: Scope }

export const BINDINGS: Binding[] = [
  { id: "save", label: "Enregistrer", key: "s", mod: true },
  { id: "find", label: "Rechercher / remplacer dans le fichier", key: "f", mod: true },
  { id: "closeTab", label: "Fermer l’onglet", key: "w", mod: true },
  { id: "nextTab", label: "Onglet suivant", key: "tab", display: "Tab", ctrl: true },
  { id: "prevTab", label: "Onglet précédent", key: "tab", display: "Tab", ctrl: true, shift: true },
  // The key left of 1 (« ` » on QWERTY, « ² » on AZERTY, where « ` » needs AltGr), as in VS Code.
  { id: "newTerminal", label: "Nouveau terminal", key: "`", code: "Backquote", ctrl: true },
  { id: "newWindow", label: "Nouvelle fenêtre", key: "n", mod: true, shift: true },
  { id: "openProject", label: "Ouvrir un dossier…", key: "o", mod: true },
  { id: "preview", label: "Aperçu Markdown / Slint", key: "v", mod: true, shift: true },
  { id: "settings", label: "Réglages", key: ",", mod: true },
  { id: "help", label: "Aide", key: "f1", display: "F1" },
  // A letter (no AltGr on any layout).
  { id: "pluginsPanel", label: "Réglages › Plugins", key: "x", mod: true, shift: true },
  // A letter: matched on the character (« M » is on the « ; » key of AZERTY).
  { id: "problems", label: "Problèmes", key: "m", mod: true, shift: true },
  // `key` is `KeyboardEvent.key` lowercased, as matched.
  { id: "cargoBuild", label: "Compiler avec Cargo", key: "f9", display: "F9", mod: true },
  // A letter (no AltGr on any layout); CodeMirror's Shift-Mod-g (previous match) yields to the window.
  { id: "gitPanel", label: "Panneau Git", key: "g", mod: true, shift: true },
  // A letter as well (no AltGr on any layout).
  { id: "gitHistory", label: "Historique Git", key: "h", mod: true, shift: true },
  // A letter (no AltGr on any layout); CodeMirror binds nothing on it.
  { id: "searchPanel", label: "Rechercher dans le projet", key: "f", mod: true, shift: true },
  // A letter (no AltGr on any layout), bound by none of CodeMirror's keymaps; D is « Bases de données » (phase 5).
  { id: "depsPanel", label: "Panneau des dépendances", key: "j", mod: true, shift: true },
  { id: "dbPanel", label: "Panneau des bases de données", key: "d", mod: true, shift: true },
  // A letter (no AltGr on any layout); not U as the plan said: on macOS Cmd+Maj+U is CodeMirror's « rétablir la sélection ».
  // D is « Bases de données », H « SSH et distant » (phase 5).
  { id: "dockerPanel", label: "Panneau Docker", key: "o", mod: true, shift: true },
  // The palette (letters: no AltGr on any layout). Ctrl+G is taken before CodeMirror's « occurrence suivante » (F3).
  { id: "palette", label: "Rechercher ou lancer une commande", key: "k", mod: true },
  { id: "quickOpen", label: "Aller au fichier", key: "p", mod: true },
  { id: "commands", label: "Afficher toutes les commandes", key: "p", mod: true, shift: true },
  { id: "goToLine", label: "Aller à la ligne", key: "g", mod: true },
  // In the fields of « Rechercher »: Alt and a letter (never AltGr, which is Ctrl+Alt).
  { id: "searchCase", label: "Respecter la casse (recherche)", key: "c", alt: true, scope: "editor" },
  { id: "searchWord", label: "Mot entier (recherche)", key: "w", alt: true, scope: "editor" },
  { id: "searchRegex", label: "Expression régulière (recherche)", key: "r", alt: true, scope: "editor" },
  // In the commit message field (« Git »).
  { id: "commit", label: "Valider le commit", key: "enter", display: "Entrée", mod: true, scope: "editor" },
  // In a diff (JetBrains' keys; F-keys are the same on every layout).
  { id: "nextChange", label: "Bloc suivant (diff)", key: "f7", display: "F7", scope: "editor" },
  { id: "prevChange", label: "Bloc précédent (diff)", key: "f7", display: "F7", shift: true, scope: "editor" },
  // Language servers. Ctrl (not Cmd) for the Space ones: Cmd+Space is Spotlight on macOS. Shift+Alt is not AltGr.
  { id: "completion", label: "Suggestions de complétion", key: " ", display: "Espace", ctrl: true, scope: "editor" },
  { id: "signature", label: "Signature de la fonction", key: " ", display: "Espace", ctrl: true, shift: true, scope: "editor" },
  { id: "definition", label: "Aller à la définition", key: "F12", scope: "editor" },
  { id: "references", label: "Rechercher les références", key: "F12", shift: true, scope: "editor" },
  { id: "format", label: "Formater le document", key: "f", shift: true, alt: true, scope: "editor" },
  { id: "rename", label: "Renommer le symbole", key: "F2", scope: "editor" },
  { id: "quickFix", label: "Afficher les corrections", key: "Enter", display: "Entrée", alt: true, scope: "editor" },
  // The terminal's suggestions: the editor's keys, in the terminal (its own scope: no conflict with « completion »).
  { id: "terminalSuggest", label: "Afficher les suggestions (terminal)", key: " ", display: "Espace", ctrl: true, scope: "terminal" },
  // In a SQL console (its own scope: Ctrl+Entrée is also the commit message's). Ctrl+F2, « Arrêter », stops its query.
  { id: "sqlRun", label: "Exécuter l’instruction (SQL)", key: "Enter", display: "Entrée", mod: true, scope: "sql" },
  { id: "sqlRunAll", label: "Exécuter tout le script (SQL)", key: "Enter", display: "Entrée", mod: true, shift: true, scope: "sql" },
  // Debugging, as in VS Code (F-keys: the same on every layout). The window takes them before the webview, whose F5
  // would reload it. F5 starts the chosen configuration, or continues a stopped program.
  { id: "debugStart", label: "Déboguer / Continuer", key: "f5", display: "F5" },
  { id: "debugRun", label: "Lancer sans débogage", key: "f5", display: "F5", ctrl: true },
  { id: "debugStop", label: "Arrêter le débogage", key: "f5", display: "F5", shift: true },
  { id: "debugPause", label: "Mettre en pause", key: "f6", display: "F6" },
  { id: "stepOver", label: "Pas à pas principal", key: "f10", display: "F10" },
  { id: "stepInto", label: "Pas à pas détaillé (entrer)", key: "f11", display: "F11" },
  { id: "stepOut", label: "Pas à pas sortant (sortir)", key: "f11", display: "F11", shift: true },
  { id: "toggleBreakpoint", label: "Point d’arrêt (ajouter / retirer)", key: "F9", scope: "editor" },
  // Tasks, as in JetBrains. Maj+F10 is also the keyboard's context menu: lists, trees and fields keep it (`keepsShiftF10`).
  { id: "runTask", label: "Exécuter la tâche choisie", key: "f10", display: "F10", shift: true },
  // Also the agent's turn when an agent panel has the focus (one key, no second « Arrêter » binding: preflight F22).
  { id: "stopTask", label: "Arrêter la tâche, le débogage ou le tour de l’agent", key: "f2", display: "F2", ctrl: true },
  // Agents (letters: no AltGr on any layout). Ctrl+Maj+K takes CodeMirror's « Supprimer la ligne » (validated by the
  // author, preflight F21; the one default conflict, `keybindings.test.ts`).
  { id: "agentsDashboard", label: "Panneau Agents", key: "a", mod: true, shift: true },
  { id: "askAgent", label: "Demander à l’agent", key: "k", mod: true, shift: true },
  // Editing, run by the code editor from these bindings (`editorShortcuts`); while unchanged, Couper / Copier / Coller
  // stay the webview's own keys.
  { id: "cut", label: "Couper", key: "x", mod: true, scope: "editor" },
  { id: "copy", label: "Copier", key: "c", mod: true, scope: "editor" },
  { id: "paste", label: "Coller", key: "v", mod: true, scope: "editor" },
  { id: "selectAll", label: "Tout sélectionner", key: "a", mod: true, scope: "editor" },
  // The physical « / » key of QWERTY (« ! » on AZERTY, where « / » needs Maj), as in VS Code: no Shift, no AltGr.
  { id: "toggleComment", label: "Commenter la ligne", key: "/", code: "Slash", mod: true, scope: "editor" },
];

// The bindings in use: the defaults until `installKeybindings` applies the user's file.
let effective: Binding[] = BINDINGS;
let version = 0;
const listeners = new Set<() => void>();

/** Replaces the bindings in use (`effectiveBindings(...).bindings`); every reader follows at once. */
export function setEffectiveBindings(bindings: Binding[]): void {
  effective = bindings;
  version++;
  for (const l of listeners) l();
}
export const bindingsVersion = () => version;
export const bindingsInUse = () => effective;
export function subscribeBindings(l: () => void): () => void {
  listeners.add(l);
  return () => void listeners.delete(l);
}
/** The binding in use for `id` (none: disabled). */
export const bindingOf = (id: ShortcutId): Binding | undefined => effective.find((b) => b.id === id);

/** Whether `e` is `b`'s keys. */
export function keysMatch(e: KeyLike, b: Keys, isMac: boolean): boolean {
  if (b.code ? e.code !== b.code : b.key.toLowerCase() !== e.key.toLowerCase()) return false;
  // Ctrl is the "mod" key off macOS: a binding uses either `mod` or `ctrl`, never both.
  const wantCtrl = Boolean(b.ctrl || (b.mod && !isMac));
  const wantMeta = Boolean(b.mod && isMac);
  return e.ctrlKey === wantCtrl && e.metaKey === wantMeta && e.shiftKey === Boolean(b.shift) && e.altKey === Boolean(b.alt);
}

/** The shortcut `e` is, among the bindings of `scope`. */
export function matchShortcut(e: KeyLike, isMac: boolean, scope: Scope = "window"): ShortcutId | null {
  return effective.find((b) => (b.scope ?? "window") === scope && keysMatch(e, b, isMac))?.id ?? null;
}

/** The default binding of `id`. */
export const defaultOf = (id: ShortcutId): Binding | undefined => BINDINGS.find((b) => b.id === id);
/** Whether `id` still has its default keys (not moved, not disabled). */
export function hasDefaultKeys(id: ShortcutId, isMac: boolean): boolean {
  const b = bindingOf(id);
  const d = defaultOf(id);
  return Boolean(b && d && sameKeys(b, d, isMac));
}

type Keys = Pick<Binding, "key" | "code" | "display" | "mod" | "ctrl" | "shift" | "alt">;

/** One keycap per key: ["Ctrl", "Maj", "K"] / ["⇧", "⌘", "K"]. `layout`: physical key → character
 * (`navigator.keyboard.getLayoutMap()`). */
export function comboKeys(b: Keys, isMac: boolean, layout?: ReadonlyMap<string, string>): string[] {
  const key = (b.code && layout?.get(b.code)) || b.display || b.key.toUpperCase();
  const ctrl = Boolean(b.ctrl || (b.mod && !isMac));
  const mods = isMac ? [ctrl && "⌃", b.alt && "⌥", b.shift && "⇧", b.mod && "⌘"] : [ctrl && "Ctrl", b.shift && "Maj", b.alt && "Alt"];
  return [...mods.filter((m): m is string => Boolean(m)), key];
}

/** "Ctrl+Maj+N" / "⇧⌘N". */
export const comboLabel = (b: Keys, isMac: boolean, layout?: ReadonlyMap<string, string>): string => comboKeys(b, isMac, layout).join(isMac ? "" : "+");

/** The keys of shortcut `id` in use ("" when disabled). */
export function shortcutLabel(id: ShortcutId, isMac: boolean, layout?: ReadonlyMap<string, string>): string {
  const b = bindingOf(id);
  return b ? comboLabel(b, isMac, layout) : "";
}

/** The QWERTY character of a physical key (its label when the layout is unknown). */
export const QWERTY: Record<string, string> = {
  Backquote: "`", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'",
  Comma: ",", Period: ".", Slash: "/", IntlBackslash: "<",
};
/** The physical key of a QWERTY character typed without Maj ("/" → Slash, "a" → KeyA, "1" → Digit1). */
export function codeOfChar(ch: string): string | undefined {
  if (/^[a-z]$/i.test(ch)) return `Key${ch.toUpperCase()}`;
  if (/^\d$/.test(ch)) return `Digit${ch}`;
  return Object.keys(QWERTY).find((c) => QWERTY[c] === ch);
}

/** The same keys, whatever the spelling: "F12" or "f12", "/" or [Slash] (a key and its physical key count as one,
 * conflicts are better reported twice than missed); Ctrl is the "mod" key off macOS. */
export function sameKeys(a: Keys, b: Keys, isMac: boolean): boolean {
  const key = (k: Keys) => k.code ?? codeOfChar(k.key.toLowerCase()) ?? k.key.toLowerCase();
  return key(a) === key(b) && !!a.shift === !!b.shift && !!a.alt === !!b.alt &&
    (isMac ? !!a.mod === !!b.mod && !!a.ctrl === !!b.ctrl : !!(a.mod || a.ctrl) === !!(b.mod || b.ctrl));
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** Window shortcuts a focused terminal leaves to the app (the others are the shell's). */
const GLOBAL_IN_TERMINAL: ShortcutId[] = ["nextTab", "prevTab", "newTerminal", "cargoBuild", "gitPanel", "gitHistory", "searchPanel", "commands", "debugStart", "debugRun", "debugStop", "debugPause", "stepOver", "stepInto", "stepOut", "runTask", "stopTask", "agentsDashboard"];

/** Shortcuts the app leaves to a focused terminal. Off macOS they use Ctrl, which shells need
 * (Ctrl+W deletes a word, Ctrl+S/Ctrl+Q flow control, Ctrl+K/Ctrl+P/Ctrl+G line editing…): only tab switching, new
 * terminal, Cargo build, the Git, search and Agents panels, the commands, the tasks and the debugging keys stay global.
 * A shortcut the user moved is judged by its new keys: the shell's when they are Ctrl and a character alone. */
export function terminalKeeps(id: ShortcutId, isMac: boolean): boolean {
  const b = bindingOf(id);
  const d = defaultOf(id);
  if (isMac || !b) return false;
  if (d && !sameKeys(b, d, isMac)) return Boolean((b.mod || b.ctrl) && !b.shift && !b.alt && (b.code || b.key.length === 1));
  return !GLOBAL_IN_TERMINAL.includes(id);
}

/** Where Maj+F10 opens the focused element's own context menu (the keyboard's way, Windows convention) instead of
 * running the task: a list, a tree, a menu, a field or a code editor. A terminal is not one (its key stays global). */
export const CONTEXT_MENU_OWNERS = '[role="tree"],[role="treeitem"],[role="list"],[role="listbox"],[role="grid"],[role="menu"],input,textarea,select,[contenteditable="true"]';
export function keepsShiftF10(target: Target): boolean {
  if (!target?.closest || target.closest(".xterm")) return false;
  return Boolean(target.closest(CONTEXT_MENU_OWNERS));
}

type Target = { closest?: (selector: string) => unknown } | null;

/** Window shortcuts a focused code editor runs itself (on its own text, from the bindings in use: `editorShortcuts`). */
export const EDITOR_RUNS: ShortcutId[] = ["save", "find"];

/** Whether the window leaves shortcut `id` (pressed as `e` on `target`) to the focused element: « Réglages ›
 * Raccourcis » recording keys, a code editor's own save and find, a terminal's shell keys, and Maj+F10 (the keys
 * themselves, not the task wherever it moved) as a list's, tree's or field's context menu. */
export function windowLeaves(id: ShortcutId, e: KeyLike, target: Target, isMac: boolean): boolean {
  if (target?.closest?.("[data-keys-recorder]")) return true;
  // The editor's text only: its key handler is on the content, not on a panel's field (the in-file search).
  if (EDITOR_RUNS.includes(id) && target?.closest?.(".cm-content")) return true;
  if (target?.closest?.(".xterm") && terminalKeeps(id, isMac)) return true;
  const shiftF10 = e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey && e.key.toLowerCase() === "f10";
  return id === "runTask" && shiftF10 && keepsShiftF10(target);
}
