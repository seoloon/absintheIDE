import type { DragEvent } from "react";
import type { DockviewApi, DockviewGroupPanel, IDockviewPanel, Position } from "dockview-react";
import { core } from "../lib/core";

/** Marks a drag from an activity-bar icon (or « Historique » in Git): dropped on the dock, that panel opens there. */
const TOOL_MIME = "application/x-absinthe-tool";

export type Tool = "files" | "search" | "git" | "dependencies" | "dbExplorer" | "docker" | "routes" | "debug" | "agentConversation" | "history" | "terminal";

/** Props that make an icon draggable as `tool`. */
export const toolDrag = (tool: Tool) => ({
  draggable: true,
  onDragStart: (e: DragEvent) => {
    e.stopPropagation(); // a side panel's heading (PanelHeading) would cancel a drag started on one of its buttons
    e.dataTransfer.setData(TOOL_MIME, tool);
    e.dataTransfer.effectAllowed = "move";
  },
});

const kindOf = (p: IDockviewPanel) => (p.params as { info?: { kind: { type: string } } } | undefined)?.info?.kind.type;

/** Moves an open panel to where it was dropped: into/beside `group`, or along an edge of the whole window. */
function moveHere(api: DockviewApi, panel: IDockviewPanel, group: DockviewGroupPanel | undefined, position: Position) {
  if (group) panel.api.moveTo({ group, position });
  else if (position !== "center") {
    const direction = position === "top" ? "above" : position === "bottom" ? "below" : position;
    panel.api.moveTo({ group: api.addGroup({ direction }) });
  }
  panel.api.setActive();
}

/** Lets the activity bar's icons be dropped anywhere on the dock: the panel opens there, or moves there if open. */
export function bindToolDnd(api: DockviewApi, windowLabel: string): () => void {
  const ours = (e: { nativeEvent: Event }) => e.nativeEvent instanceof DragEvent && !!e.nativeEvent.dataTransfer?.types.includes(TOOL_MIME);
  const subs = [
    api.onUnhandledDragOver((e) => {
      if (!e.getData() && ours(e)) e.accept();
    }),
    api.onDidDrop((e) => {
      if (e.getData() || !ours(e)) return;
      const tool = (e.nativeEvent as globalThis.DragEvent).dataTransfer!.getData(TOOL_MIME) as Tool;
      const { group, position } = e;
      if (tool === "terminal") {
        // A new terminal each time, like the icon's click.
        void core.openTerminal(windowLabel).then((p) => { const panel = api.getPanel(p.id); if (panel) moveHere(api, panel, group, position); });
        return;
      }
      const open = api.panels.find((p) => kindOf(p) === tool);
      if (open) moveHere(api, open, group, position);
      else void core.addPanel(windowLabel, { type: tool }, { groupId: group?.id ?? null, position }).then((p) => api.getPanel(p.id)?.api.setActive());
    }),
  ];
  return () => subs.forEach((s) => s.dispose());
}
