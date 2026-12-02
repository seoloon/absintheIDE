/** Phase 1 shortcuts (customization arrives in Phase 3). `Mod` = Cmd on macOS, Ctrl elsewhere.
 * Single source of truth: matching, tooltips, menus and the list in « Réglages » all read `BINDINGS`. */
export type ShortcutId = "save" | "closeTab" | "nextTab" | "prevTab" | "newTerminal" | "newWindow" | "openProject" | "find" | "settings" | "preview";

export interface KeyLike { key: string; code?: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }

/** `key`: the character (follows the keyboard layout). `code`: the physical key, for keys whose character
 * needs AltGr on some layouts. `display`: how the key is written when it is not its own label. */
export interface Binding { id: ShortcutId; label: string; key: string; code?: string; display?: string; mod?: boolean; ctrl?: boolean; shift?: boolean }

export const BINDINGS: Binding[] = [
  { id: "save", label: "Enregistrer", key: "s", mod: true },
  { id: "find", label: "Rechercher / remplacer dans le fichier", key: "f", mod: true },
  { id: "closeTab", label: "Fermer l’onglet", key: "w", mod: true },
  { id: "nextTab", label: "Onglet suivant", key: "tab", display: "Tab", ctrl: true },
  { id: "prevTab", label: "Onglet précédent", key: "tab", display: "Tab", ctrl: true, shift: true },
  // The key left of 1 (« ` » on QWERTY, « ² » on AZERTY, where « ` » needs AltGr), as in VS Code.
  { id: "newTerminal", label: "Nouveau terminal", key: "`", code: "Backquote", ctrl: true },
  { id: "newWindow", label: "Nouvelle fenêtre", key: "n", mod: true, shift: true },
  { id: "openProject", label: "Ouvrir un dossier", key: "o", mod: true },
  { id: "preview", label: "Aperçu Markdown", key: "v", mod: true, shift: true },
  { id: "settings", label: "Réglages", key: ",", mod: true },
];

export function matchShortcut(e: KeyLike, isMac: boolean): ShortcutId | null {
  const key = e.key.toLowerCase();
  for (const b of BINDINGS) {
    if (b.code ? e.code !== b.code : b.key !== key) continue;
    // Ctrl is the "mod" key off macOS: a binding uses either `mod` or `ctrl`, never both.
    const wantCtrl = Boolean(b.ctrl || (b.mod && !isMac));
    const wantMeta = Boolean(b.mod && isMac);
    if (e.ctrlKey === wantCtrl && e.metaKey === wantMeta && e.shiftKey === Boolean(b.shift) && !e.altKey) return b.id;
  }
  return null;
}

/** "Ctrl+Maj+N" / "⇧⌘N". `layout`: physical key → character (`navigator.keyboard.getLayoutMap()`). */
export function shortcutLabel(id: ShortcutId, isMac: boolean, layout?: ReadonlyMap<string, string>): string {
  const b = BINDINGS.find((x) => x.id === id);
  if (!b) return "";
  const key = (b.code && layout?.get(b.code)) || b.display || b.key.toUpperCase();
  const ctrl = Boolean(b.ctrl || (b.mod && !isMac));
  if (isMac) return `${ctrl ? "⌃" : ""}${b.shift ? "⇧" : ""}${b.mod ? "⌘" : ""}${key}`;
  return [ctrl && "Ctrl", b.shift && "Maj", key].filter(Boolean).join("+");
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** Shortcuts the app leaves to a focused terminal. Off macOS they use Ctrl, which shells need
 * (Ctrl+W deletes a word, Ctrl+S/Ctrl+Q flow control…): only tab switching and new terminal stay global. */
export function terminalKeeps(id: ShortcutId, isMac: boolean): boolean {
  return !isMac && id !== "nextTab" && id !== "prevTab" && id !== "newTerminal";
}
