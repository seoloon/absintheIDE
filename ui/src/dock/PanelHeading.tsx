import { useRef, type ReactNode } from "react";
import { LocalSelectionTransfer, PanelTransfer, type IDockviewPanelProps } from "dockview-react";
import { beginCrossWindowDrag } from "./crossWindowDnd";
import { useWorkbench } from "../workbench/context";

/** A side panel's heading (jet-01 « EXPLORATEUR »). Its group shows no tab strip, so the heading is the panel's drag
 * handle, as its tab would be: same transfer as a dockview tab (drop zones of every group, other windows). */
export function PanelHeading({ panel, className, children }: { panel: IDockviewPanelProps; className: string; children: ReactNode }) {
  // Where the press started: a drag from one of the heading's buttons or fields is not a panel drag.
  const from = useRef<Element | null>(null);
  const { windowLabel } = useWorkbench();
  return (
    <div
      className={`${className} cursor-grab active:cursor-grabbing [&_button]:cursor-default [&_input]:cursor-text`}
      draggable
      onPointerDown={(e) => { from.current = e.target as Element; }}
      onDragStart={(e) => {
        if (from.current?.closest("button, input, textarea, select, a, [role=button]")) return void e.preventDefault();
        const transfer = LocalSelectionTransfer.getInstance<PanelTransfer>();
        transfer.setData([new PanelTransfer(panel.containerApi.id, panel.api.group.id, panel.api.id)], PanelTransfer.prototype);
        e.dataTransfer.effectAllowed = "move";
        beginCrossWindowDrag(e.nativeEvent, windowLabel, panel.api.id);
        e.currentTarget.addEventListener("dragend", () => setTimeout(() => transfer.clearData(PanelTransfer.prototype), 0), { once: true });
      }}
    >
      {children}
    </div>
  );
}
