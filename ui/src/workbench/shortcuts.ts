import { useEffect, useState } from "react";
import { isMac, matchShortcut, shortcutLabel, type ShortcutId } from "./keymap";

type LayoutMap = ReadonlyMap<string, string>;
let layout: LayoutMap | undefined;
// Chromium (WebView2) tells which character each physical key types; WebKit does not (labels fall back).
const layoutReady: Promise<void> =
  (navigator as Navigator & { keyboard?: { getLayoutMap?: () => Promise<LayoutMap> } }).keyboard?.getLayoutMap?.()
    .then((m) => { layout = m; }, () => {}) ?? Promise.resolve();

/** Shortcut labels for this platform and keyboard layout ("Ctrl+²" on AZERTY). */
export function useShortcutLabel(): (id: ShortcutId) => string {
  const [, rerender] = useState(0);
  useEffect(() => {
    if (!layout) void layoutReady.then(() => rerender(1));
  }, []);
  return (id) => shortcutLabel(id, isMac, layout);
}

/** Window-wide shortcuts (capture phase, before focused widgets): `handler` gets every recognised one. */
export function bindShortcuts(handler: (id: ShortcutId, e: KeyboardEvent) => void): () => void {
  const onKey = (e: KeyboardEvent) => {
    const id = matchShortcut(e, isMac);
    if (id) handler(id, e);
  };
  window.addEventListener("keydown", onKey, true);
  return () => window.removeEventListener("keydown", onKey, true);
}
