import { useDialogs } from "@coresys/cscl-ui";

/** Shows an error (a failed copy, paste or action): the dialog FileTree used for its operations. */
export type Fail = (e: unknown) => unknown;

export function useFail(): Fail {
  const dialogs = useDialogs();
  return (e) => dialogs.confirm({ title: "Opération impossible", body: String(e), confirmLabel: "Fermer", destructive: false });
}

/** Resolves to whether the text was copied (a failure goes to `fail`). */
export const copyText = (text: string, fail: Fail): Promise<boolean> =>
  navigator.clipboard.writeText(text).then(() => true, (e) => { fail(e); return false; });

/** `use` gets the clipboard's text; a refused read goes to `fail`. */
export const pasteText = (use: (text: string) => void, fail: Fail): Promise<void> => navigator.clipboard.readText().then(use, (e) => { fail(e); });
