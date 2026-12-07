import { useDialogs } from "@coresys/cscl-ui";
import type { EditorView } from "@codemirror/view";
import { tr } from "./i18n.ts";

/** Shows an error (a failed copy, paste or action): the dialog FileTree used for its operations. */
export type Fail = (e: unknown) => unknown;

export function useFail(): Fail {
  const dialogs = useDialogs();
  return (e) => dialogs.confirm({ title: tr("clipboard.operation_failed"), body: String(e), confirmLabel: tr("clipboard.close"), destructive: false });
}

/** Resolves to whether the text was copied (a failure goes to `fail`). */
export const copyText = (text: string, fail: Fail): Promise<boolean> =>
  navigator.clipboard.writeText(text).then(() => true, (e) => { fail(e); return false; });

/** `use` gets the clipboard's text; a refused read goes to `fail`. */
export const pasteText = (use: (text: string) => void, fail: Fail): Promise<void> => navigator.clipboard.readText().then(use, (e) => { fail(e); });

/** Couper, Copier, Coller in a code editor, for its shortcuts once they are not the webview's own keys
 * (`editorShortcuts`) and for its menus. */
export function editorClipboard(fail: Fail) {
  const selected = (v: EditorView) => v.state.selection.ranges.filter((r) => !r.empty).map((r) => v.state.sliceDoc(r.from, r.to)).join(v.state.lineBreak);
  const replace = (v: EditorView, text: string, userEvent: string) => { v.focus(); v.dispatch({ ...v.state.replaceSelection(text), userEvent, scrollIntoView: true }); };
  return {
    selected,
    cut: (v: EditorView) => { const t = selected(v); if (t && !v.state.readOnly) void copyText(t, fail).then((ok) => ok && replace(v, "", "delete.cut")); },
    copy: (v: EditorView) => { const t = selected(v); if (t) void copyText(t, fail); },
    paste: (v: EditorView) => { if (!v.state.readOnly) void pasteText((t) => replace(v, t, "input.paste"), fail); },
  };
}
