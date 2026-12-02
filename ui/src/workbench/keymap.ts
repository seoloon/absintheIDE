/** Phase 1 shortcuts (customization arrives in Phase 3). `Mod` = Cmd on macOS, Ctrl elsewhere. */
export type ShortcutId = "save" | "closeTab" | "nextTab" | "prevTab" | "newTerminal" | "newWindow" | "openProject" | "find" | "settings" | "preview";

export interface KeyLike { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }

interface Binding { id: ShortcutId; key: string; mod?: boolean; ctrl?: boolean; shift?: boolean }

const BINDINGS: Binding[] = [
  { id: "save", key: "s", mod: true },
  { id: "closeTab", key: "w", mod: true },
  { id: "find", key: "f", mod: true },
  { id: "openProject", key: "o", mod: true },
  { id: "settings", key: ",", mod: true },
  { id: "preview", key: "v", mod: true, shift: true },
  { id: "newWindow", key: "n", mod: true, shift: true },
  { id: "newTerminal", key: "`", ctrl: true },
  // Ctrl+Tab on every platform, as in browsers and JetBrains IDEs.
  { id: "nextTab", key: "tab", ctrl: true },
  { id: "prevTab", key: "tab", ctrl: true, shift: true },
];

export function matchShortcut(e: KeyLike, isMac: boolean): ShortcutId | null {
  const key = e.key.toLowerCase();
  for (const b of BINDINGS) {
    if (b.key !== key) continue;
    // Ctrl is the "mod" key off macOS: a binding uses either `mod` or `ctrl`, never both.
    const wantCtrl = Boolean(b.ctrl || (b.mod && !isMac));
    const wantMeta = Boolean(b.mod && isMac);
    if (e.ctrlKey === wantCtrl && e.metaKey === wantMeta && e.shiftKey === Boolean(b.shift) && !e.altKey) return b.id;
  }
  return null;
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** Shortcuts the app leaves to a focused terminal. Off macOS they use Ctrl, which shells need
 * (Ctrl+W deletes a word, Ctrl+S/Ctrl+Q flow control…): only tab switching and new terminal stay global. */
export function terminalKeeps(id: ShortcutId, isMac: boolean): boolean {
  return !isMac && id !== "nextTab" && id !== "prevTab" && id !== "newTerminal";
}
