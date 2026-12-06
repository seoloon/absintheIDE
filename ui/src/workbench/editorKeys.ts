import { Prec, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { defaultOf, hasDefaultKeys, isMac, keysMatch, matchShortcut, type ShortcutId } from "./keymap.ts";

/** The webview's own clipboard keys: left to it while unchanged (CodeMirror then copies a whole line without a
 * selection, keeps the clipboard's formats…). */
const NATIVE: ShortcutId[] = ["cut", "copy", "paste"];

/** Shortcuts run by a code editor, from the bindings in use (« Réglages › Raccourcis »), before CodeMirror's own
 * keymaps: matched at each key, so a change applies at once.
 * - Editor bindings, and the window's `EDITOR_RUNS` (save, find: the window leaves them to a focused editor).
 * - A matched key is always taken, even when its command does nothing there (Ctrl+Espace never types a space).
 * - A command moved or disabled loses its default keys here too (CodeMirror's or the webview's own), unless another
 *   shortcut now has them. */
export function editorShortcuts(commands: Partial<Record<ShortcutId, (view: EditorView) => unknown>>): Extension {
  return Prec.high(EditorView.domEventHandlers({
    keydown: (e, view) => {
      for (const scope of ["sql", "editor", "window"] as const) {
        const id = matchShortcut(e, isMac, scope);
        const run = id && commands[id];
        if (!run) continue;
        if (NATIVE.includes(id) && hasDefaultKeys(id, isMac)) return false;
        e.preventDefault();
        run(view);
        return true;
      }
      if (matchShortcut(e, isMac, "editor") || matchShortcut(e, isMac, "window")) return false;
      const moved = (Object.keys(commands) as ShortcutId[]).some((id) => commands[id] && !hasDefaultKeys(id, isMac) && keysMatch(e, defaultOf(id)!, isMac));
      if (!moved) return false;
      e.preventDefault();
      return true;
    },
  }));
}
