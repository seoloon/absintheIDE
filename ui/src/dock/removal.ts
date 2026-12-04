/** A panel left the window's dock: close it in the core only if it is still gone once the current task ends.
 * « Réinitialiser la disposition » (and a rejected saved layout) clear the dock and put the same panels back in the
 * same task: those must stay open in the core (a terminal would be killed, a document released). Decided from the
 * dock itself, not from a flag set beside it: a flag in another copy of the module (hot reload) was not seen, and the
 * core closed every panel the window still showed. */
export function closeIfGone(id: string, present: (id: string) => boolean, close: (id: string) => void): void {
  queueMicrotask(() => {
    if (!present(id)) close(id);
  });
}
