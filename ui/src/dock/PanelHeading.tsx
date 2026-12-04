import { useEffect, useRef, type ReactNode } from "react";
import { getPanelData, LocalSelectionTransfer, PanelTransfer, type IDockviewPanelProps } from "dockview-react";
import { beginCrossWindowDrag } from "./crossWindowDnd";
import { useWorkbench } from "../workbench/context";

/** A side panel's heading (jet-01 « EXPLORATEUR »). Its group shows no tab strip, so the heading is the panel's drag
 * handle, as its tab would be: same transfer as a dockview tab (drop zones of every group, other windows). */
export function PanelHeading({ panel, className, children }: { panel: IDockviewPanelProps; className: string; children: ReactNode }) {
  // Where the press started: a drag from one of the heading's buttons or fields is not a panel drag.
  const from = useRef<Element | null>(null);
  const { windowLabel } = useWorkbench();
  const id = panel.api.id;
  // The transfer is cleared on `dragend`; if the heading goes first (the panel closed or moved by the core mid-drag),
  // clear it here, or a later unrelated drag would show drop zones for a panel that is gone.
  const clear = () => {
    if (getPanelData()?.panelId === id) LocalSelectionTransfer.getInstance<PanelTransfer>().clearData(PanelTransfer.prototype);
  };
  useEffect(() => clear, [id]);
  return (
    <div
      className={`${className} cursor-grab active:cursor-grabbing [&_button]:cursor-default [&_input]:cursor-text`}
      draggable
      onPointerDown={(e) => { from.current = e.target as Element; }}
      onDragStart={(e) => {
        if (from.current?.closest("button, input, textarea, select, a, [role=button]")) return void e.preventDefault();
        LocalSelectionTransfer.getInstance<PanelTransfer>().setData([new PanelTransfer(panel.containerApi.id, panel.api.group.id, id)], PanelTransfer.prototype);
        e.dataTransfer.effectAllowed = "move";
        beginCrossWindowDrag(e.nativeEvent, windowLabel, id);
        e.currentTarget.addEventListener("dragend", () => setTimeout(clear, 0), { once: true });
      }}
    >
      {children}
    </div>
  );
}
