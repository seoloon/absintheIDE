import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { IDockviewHeaderActionsProps } from "dockview-react";
import { Columns2, SquareArrowOutUpRight } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";
import { core } from "../lib/core";

/** Right side of each tab bar: split the active tab to the right, or detach it into its own window. */
export function GroupActions(props: IDockviewHeaderActionsProps) {
  const active = props.activePanel;
  if (!active) return null;
  const self = getCurrentWebviewWindow().label;

  const split = () => {
    const group = props.containerApi.addGroup({ referenceGroup: props.group.id, direction: "right" });
    active.api.moveTo({ group });
  };
  const detach = async () => {
    const w = await core.newWindow(self, false);
    await core.movePanel(active.id, self, w, null);
  };

  return (
    <div className="flex h-full items-center gap-0.5 pr-1.5">
      {props.group.panels.length > 1 && (
        <IconButton aria-label="Diviser à droite" size="sm" variant="ghost" onClick={split}>
          <Columns2 size={16} strokeWidth={1.75} />
        </IconButton>
      )}
      <IconButton aria-label="Détacher dans une nouvelle fenêtre" size="sm" variant="ghost" onClick={() => void detach()}>
        <SquareArrowOutUpRight size={16} strokeWidth={1.75} />
      </IconButton>
    </div>
  );
}
