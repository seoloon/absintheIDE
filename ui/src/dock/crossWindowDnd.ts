import type { DockviewApi } from "dockview-react";
import { core } from "../lib/core";

/** Marks a tab drag as an Absinthe panel so another window (another webview) can recognise it. */
export const PANEL_MIME = "application/x-absinthe-panel";

const isOurs = (e: Event) => e instanceof DragEvent && !!e.dataTransfer?.types.includes(PANEL_MIME);

/** Lets panels leave this window by drag and drop, and accepts panels dragged from other windows (ADR 0004). */
export function bindCrossWindowDnd(api: DockviewApi, windowLabel: string): () => void {
  const subs = [
    api.onWillDragPanel((e) => {
      const id = e.panel.id;
      if (!(e.nativeEvent instanceof DragEvent)) return;
      e.nativeEvent.dataTransfer?.setData(PANEL_MIME, id);
      void core.beginPanelDrag(windowLabel, id);
      e.nativeEvent.target?.addEventListener("dragend", () => void core.endPanelDragOutside(windowLabel, id), { once: true });
    }),
    // Drags dockview doesn't own (getData() empty) come from another window.
    api.onUnhandledDragOver((e) => {
      if (!e.getData() && isOurs(e.nativeEvent)) e.accept();
    }),
    api.onDidDrop((e) => {
      if (e.getData() || !isOurs(e.nativeEvent)) return;
      void core.dropPanelHere(windowLabel, { groupId: e.group?.id ?? null, position: e.position });
    }),
  ];
  return () => subs.forEach((s) => s.dispose());
}
