import { invoke } from "@tauri-apps/api/core";
import type { DockviewApi } from "dockview-react";

/** Marks a tab drag as an Absinthe panel so another window (another webview) can recognise it. */
export const PANEL_MIME = "application/x-absinthe-panel";

const isOurs = (e: Event) => e instanceof DragEvent && !!e.dataTransfer?.types.includes(PANEL_MIME);

/** Lets panels leave this window by drag and drop, and accepts panels dragged from other windows. */
export function bindCrossWindowDnd(api: DockviewApi, windowLabel: string): () => void {
  const subs = [
    // Source side.
    api.onWillDragPanel((e) => {
      const id = e.panel.id;
      if (!(e.nativeEvent instanceof DragEvent)) return;
      e.nativeEvent.dataTransfer?.setData(PANEL_MIME, id);
      void invoke("begin_panel_drag", { id });
      e.nativeEvent.target?.addEventListener("dragend", () => void invoke("end_panel_drag_outside", { id }), { once: true });
    }),
    // Target side: drags dockview doesn't own (getData() empty) come from another window.
    api.onUnhandledDragOver((e) => {
      if (!e.getData() && isOurs(e.nativeEvent)) e.accept();
    }),
    api.onDidDrop((e) => {
      if (e.getData() || !isOurs(e.nativeEvent)) return;
      void invoke("drop_panel_here", { window: windowLabel, drop: { groupId: e.group?.id ?? null, position: e.position } });
    }),
  ];
  return () => subs.forEach((s) => s.dispose());
}
