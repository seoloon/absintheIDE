import type { MenuEntry } from "@coresys/cscl-ui";
import { isMac, shortcutLabel, type ShortcutId } from "../workbench/keymap";

type Field = HTMLInputElement | HTMLTextAreaElement;
type Anchor = { clientX: number; clientY: number; preventDefault: () => void; stopPropagation?: () => void };

const label = (text: string, id: ShortcutId) => `${text} (${shortcutLabel(id, isMac)})`;

/** Couper, Copier, Coller, Tout sélectionner for a text field (React sees the change through its input event). */
export function textMenu(el: Field): MenuEntry[] {
  const [from, to] = [el.selectionStart ?? 0, el.selectionEnd ?? 0];
  const selected = el.value.slice(from, to);
  const editable = !el.readOnly && !el.disabled;
  const write = (text: string) => { el.focus(); el.setSelectionRange(from, to); document.execCommand("insertText", false, text); };
  return [
    { type: "item", key: "cut", label: label("Couper", "cut"), disabled: !editable || !selected, onSelect: () => void navigator.clipboard.writeText(selected).then(() => write("")) },
    { type: "item", key: "copy", label: label("Copier", "copy"), disabled: !selected, onSelect: () => void navigator.clipboard.writeText(selected) },
    { type: "item", key: "paste", label: label("Coller", "paste"), disabled: !editable, onSelect: () => void navigator.clipboard.readText().then(write) },
    { type: "separator", key: "s" },
    { type: "item", key: "all", label: label("Tout sélectionner", "selectAll"), onSelect: () => { el.focus(); el.select(); } },
  ];
}

/** No browser menu anywhere: menus are the app's (each zone opens its own); text fields get `textMenu`. */
export function installContextMenu(open: (e: Anchor, items: MenuEntry[]) => void): () => void {
  const onMenu = (e: MouseEvent) => {
    e.preventDefault();
    const el = (e.target as Element | null)?.closest?.("input, textarea") as Field | null;
    // Not the terminal's hidden textarea; not a checkbox or a button (no text selection).
    if (!el || el.closest(".xterm") || el.selectionStart == null) return;
    open(e, textMenu(el)); // stops the event: a row's menu (e.g. the rename field's) does not open too
  };
  window.addEventListener("contextmenu", onMenu, true);
  return () => window.removeEventListener("contextmenu", onMenu, true);
}
