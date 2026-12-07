import { useEffect, useRef } from "react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { isMac, shortcutLabel, type ShortcutId } from "../workbench/keymap";
import { copyText, pasteText, useFail, type Fail } from "./clipboard";
import { ClipboardPaste, Copy, Scissors, TextSelect } from "lucide-react";
import { tr } from "./i18n.ts";

type Field = HTMLInputElement | HTMLTextAreaElement;
type Anchor = { clientX: number; clientY: number; preventDefault: () => void; stopPropagation?: () => void };

const key = (id: ShortcutId) => shortcutLabel(id, isMac);

/** Couper, Copier, Coller, Tout sélectionner for a text field (React sees the change through its input event). */
export function textMenu(el: Field, fail: Fail): MenuEntry[] {
  const [from, to] = [el.selectionStart ?? 0, el.selectionEnd ?? 0];
  const selected = el.value.slice(from, to);
  const editable = !el.readOnly && !el.disabled;
  const write = (text: string) => { el.focus(); el.setSelectionRange(from, to); document.execCommand("insertText", false, text); };
  return [
    { type: "item", icon: Scissors, key: "cut", label: tr("textMenu.cut"), shortcut: key("cut"), disabled: !editable || !selected, onSelect: () => void copyText(selected, fail).then((ok) => ok && write("")) },
    { type: "item", icon: Copy, key: "copy", label: tr("textMenu.copy"), shortcut: key("copy"), disabled: !selected, onSelect: () => void copyText(selected, fail) },
    { type: "item", icon: ClipboardPaste, key: "paste", label: tr("textMenu.paste"), shortcut: key("paste"), disabled: !editable, onSelect: () => void pasteText(write, fail) },
    { type: "separator", key: "s" },
    { type: "item", icon: TextSelect, key: "all", label: tr("textMenu.select_all"), shortcut: key("selectAll"), onSelect: () => { el.focus(); el.select(); } },
  ];
}

/** No browser menu anywhere: menus are the app's (each zone opens its own, which stops the event). Text fields get
 * `textMenu`; elsewhere, a zone without a menu offers to copy the page's selection, if there is one. */
export function installContextMenu(open: (e: Anchor, items: MenuEntry[]) => void, fail: Fail): () => void {
  const onCapture = (e: MouseEvent) => {
    e.preventDefault();
    const el = (e.target as Element | null)?.closest?.("input, textarea") as Field | null;
    // Not the terminal's hidden textarea; not a checkbox or a button (no text selection).
    if (!el || el.closest(".xterm") || el.selectionStart == null) return;
    open(e, textMenu(el, fail)); // stops the event: a row's menu (e.g. the rename field's) does not open too
  };
  const onBubble = (e: MouseEvent) => {
    const selection = getSelection();
    const text = selection?.toString() ?? "";
    if (!text) return;
    // Markdown preview, Home, dialogs: text the app lets the user select.
    const region = (e.target as Element | null)?.closest?.(".selectable");
    open(e, [
      { type: "item", icon: Copy, key: "copy", label: tr("textMenu.copy"), shortcut: key("copy"), onSelect: () => void copyText(text, fail) },
      ...(region ? [{ type: "item", icon: TextSelect, key: "all", label: tr("textMenu.select_all"), shortcut: key("selectAll"), onSelect: () => selection!.selectAllChildren(region) } as const] : []),
    ]);
  };
  window.addEventListener("contextmenu", onCapture, true);
  window.addEventListener("contextmenu", onBubble);
  return () => {
    window.removeEventListener("contextmenu", onCapture, true);
    window.removeEventListener("contextmenu", onBubble);
  };
}

/** The window-wide right-click (inside the dialogs provider: errors are shown in a dialog). */
export function GlobalMenu() {
  const menu = useContextMenu();
  const fail = useFail();
  const failRef = useRef(fail);
  failRef.current = fail;
  const { open } = menu;
  useEffect(() => installContextMenu(open, (e) => failRef.current(e)), []); // `open` only sets this component's state
  return menu.element;
}
