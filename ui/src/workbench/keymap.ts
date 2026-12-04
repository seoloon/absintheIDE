/** Phase 1 shortcuts (customization arrives in Phase 3). `Mod` = Cmd on macOS, Ctrl elsewhere.
 * Single source of truth: matching, tooltips, menus and the list in « Réglages » all read `BINDINGS`. */
export type ShortcutId = "save" | "closeTab" | "nextTab" | "prevTab" | "newTerminal" | "newWindow" | "openProject" | "find" | "settings" | "preview" | "problems" | "cargoBuild"
  | "completion" | "signature" | "definition" | "references" | "format" | "rename" | "quickFix"
  | "cut" | "copy" | "paste" | "selectAll" | "toggleComment"
  | "debugStart" | "debugRun" | "debugStop" | "debugPause" | "stepOver" | "stepInto" | "stepOut" | "toggleBreakpoint"
  | "gitPanel" | "gitHistory" | "commit" | "nextChange" | "prevChange"
  | "runTask" | "stopTask"
  | "searchPanel" | "searchCase" | "searchWord" | "searchRegex"
  | "palette" | "quickOpen" | "commands" | "goToLine";

export interface KeyLike { key: string; code?: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }

/** `key`: the character (follows the keyboard layout). `code`: the physical key, for keys whose character
 * needs AltGr on some layouts. `display`: how the key is written when it is not its own label.
 * `editor`: handled by the focused code editor's keymap (`cmKey`) or field, not by the window. */
export interface Binding { id: ShortcutId; label: string; key: string; code?: string; display?: string; mod?: boolean; ctrl?: boolean; shift?: boolean; alt?: boolean; editor?: boolean }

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
  // The palette (letters: no AltGr on any layout). Ctrl+G is taken before CodeMirror's « occurrence suivante » (F3).
  { id: "palette", label: "Rechercher ou lancer une commande", key: "k", mod: true },
  { id: "quickOpen", label: "Aller au fichier", key: "p", mod: true },
  { id: "commands", label: "Afficher toutes les commandes", key: "p", mod: true, shift: true },
  { id: "goToLine", label: "Aller à la ligne", key: "g", mod: true },
  // In the fields of « Rechercher »: Alt and a letter (never AltGr, which is Ctrl+Alt).
  { id: "searchCase", label: "Respecter la casse (recherche)", key: "c", alt: true, editor: true },
  { id: "searchWord", label: "Mot entier (recherche)", key: "w", alt: true, editor: true },
  { id: "searchRegex", label: "Expression régulière (recherche)", key: "r", alt: true, editor: true },
  // In the commit message field (« Git »).
  { id: "commit", label: "Valider le commit", key: "enter", display: "Entrée", mod: true, editor: true },
  // In a diff (JetBrains' keys; F-keys are the same on every layout).
  { id: "nextChange", label: "Bloc suivant (diff)", key: "f7", display: "F7", editor: true },
  { id: "prevChange", label: "Bloc précédent (diff)", key: "f7", display: "F7", shift: true, editor: true },
  // Language servers. Ctrl (not Cmd) for the Space ones: Cmd+Space is Spotlight on macOS. Shift+Alt is not AltGr.
  { id: "completion", label: "Suggestions de complétion", key: " ", display: "Espace", ctrl: true, editor: true },
  { id: "signature", label: "Signature de la fonction", key: " ", display: "Espace", ctrl: true, shift: true, editor: true },
  { id: "definition", label: "Aller à la définition", key: "F12", editor: true },
  { id: "references", label: "Rechercher les références", key: "F12", shift: true, editor: true },
  { id: "format", label: "Formater le document", key: "f", shift: true, alt: true, editor: true },
  { id: "rename", label: "Renommer le symbole", key: "F2", editor: true },
  { id: "quickFix", label: "Afficher les corrections", key: "Enter", display: "Entrée", alt: true, editor: true },
  // Debugging, as in VS Code (F-keys: the same on every layout). The window takes them before the webview, whose F5
  // would reload it. F5 starts the chosen configuration, or continues a stopped program.
  { id: "debugStart", label: "Déboguer / Continuer", key: "f5", display: "F5" },
  { id: "debugRun", label: "Lancer sans débogage", key: "f5", display: "F5", ctrl: true },
  { id: "debugStop", label: "Arrêter le débogage", key: "f5", display: "F5", shift: true },
  { id: "debugPause", label: "Mettre en pause", key: "f6", display: "F6" },
  { id: "stepOver", label: "Pas à pas principal", key: "f10", display: "F10" },
  { id: "stepInto", label: "Pas à pas détaillé (entrer)", key: "f11", display: "F11" },
  { id: "stepOut", label: "Pas à pas sortant (sortir)", key: "f11", display: "F11", shift: true },
  { id: "toggleBreakpoint", label: "Point d’arrêt (ajouter / retirer)", key: "F9", editor: true },
  // Tasks, as in JetBrains. Maj+F10 is also the keyboard's context menu: lists, trees and fields keep it (`keepsShiftF10`).
  { id: "runTask", label: "Exécuter la tâche choisie", key: "f10", display: "F10", shift: true },
  { id: "stopTask", label: "Arrêter la tâche (ou le débogage)", key: "f2", display: "F2", ctrl: true },
  // Editing: the platform's and CodeMirror's own keys, listed for the menus and « Réglages ».
  { id: "cut", label: "Couper", key: "x", mod: true, editor: true },
  { id: "copy", label: "Copier", key: "c", mod: true, editor: true },
  { id: "paste", label: "Coller", key: "v", mod: true, editor: true },
  { id: "selectAll", label: "Tout sélectionner", key: "a", mod: true, editor: true },
  // The physical « / » key of QWERTY (« ! » on AZERTY, where « / » needs Maj), as in VS Code: no Shift, no AltGr.
  { id: "toggleComment", label: "Commenter la ligne", key: "/", code: "Slash", mod: true, editor: true },
];

/** `editor`: match the bindings of the focused code editor instead of the window's. */
export function matchShortcut(e: KeyLike, isMac: boolean, editor = false): ShortcutId | null {
  const key = e.key.toLowerCase();
  for (const b of BINDINGS) {
    if (Boolean(b.editor) !== editor || (b.code ? e.code !== b.code : b.key !== key)) continue;
    // Ctrl is the "mod" key off macOS: a binding uses either `mod` or `ctrl`, never both.
    const wantCtrl = Boolean(b.ctrl || (b.mod && !isMac));
    const wantMeta = Boolean(b.mod && isMac);
    if (e.ctrlKey === wantCtrl && e.metaKey === wantMeta && e.shiftKey === Boolean(b.shift) && e.altKey === Boolean(b.alt)) return b.id;
  }
  return null;
}

/** "Ctrl+Maj+N" / "⇧⌘N". `layout`: physical key → character (`navigator.keyboard.getLayoutMap()`). */
export function shortcutLabel(id: ShortcutId, isMac: boolean, layout?: ReadonlyMap<string, string>): string {
  const b = BINDINGS.find((x) => x.id === id);
  if (!b) return "";
  const key = (b.code && layout?.get(b.code)) || b.display || b.key.toUpperCase();
  const ctrl = Boolean(b.ctrl || (b.mod && !isMac));
  if (isMac) return `${ctrl ? "⌃" : ""}${b.alt ? "⌥" : ""}${b.shift ? "⇧" : ""}${b.mod ? "⌘" : ""}${key}`;
  return [ctrl && "Ctrl", b.shift && "Maj", b.alt && "Alt", key].filter(Boolean).join("+");
}

/** The CodeMirror key name of an editor binding ("Alt-Shift-f", "Ctrl-Space"). */
export function cmKey(id: ShortcutId): string {
  const b = BINDINGS.find((x) => x.id === id)!;
  return [b.ctrl && "Ctrl", b.mod && "Mod", b.alt && "Alt", b.shift && "Shift", b.key === " " ? "Space" : b.key].filter(Boolean).join("-");
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** Shortcuts the app leaves to a focused terminal. Off macOS they use Ctrl, which shells need
 * (Ctrl+W deletes a word, Ctrl+S/Ctrl+Q flow control, Ctrl+K/Ctrl+P/Ctrl+G line editing…): only tab switching, new
 * terminal, Cargo build, the Git and search panels, the commands, the tasks and the debugging keys stay global. */
export function terminalKeeps(id: ShortcutId, isMac: boolean): boolean {
  return !isMac && !["nextTab", "prevTab", "newTerminal", "cargoBuild", "gitPanel", "gitHistory", "searchPanel", "commands", "debugStart", "debugRun", "debugStop", "debugPause", "stepOver", "stepInto", "stepOut", "runTask", "stopTask"].includes(id);
}

/** Where Maj+F10 opens the focused element's own context menu (the keyboard's way, Windows convention) instead of
 * running the task: a list, a tree, a menu, a field or a code editor. A terminal is not one (its key stays global). */
export const CONTEXT_MENU_OWNERS = '[role="tree"],[role="treeitem"],[role="list"],[role="listbox"],[role="grid"],[role="menu"],input,textarea,select,[contenteditable="true"]';
export function keepsShiftF10(target: { closest?: (selector: string) => unknown } | null): boolean {
  if (!target?.closest || target.closest(".xterm")) return false;
  return Boolean(target.closest(CONTEXT_MENU_OWNERS));
}
