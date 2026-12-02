import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { DockviewDefaultTab, type IDockviewPanelHeaderProps } from "dockview-react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { closePanelSafely } from "./closePanel";

/** Default dockview tab + right-click "Envoyer vers la fenêtre…" (always available, fallback B of ADR 0004). */
export function Tab(props: IDockviewPanelHeaderProps) {
  const menu = useContextMenu();
  const dialogs = useDialogs();
  const id = props.api.id;
  const self = getCurrentWebviewWindow().label;

  const onContextMenu = async (e: React.MouseEvent) => {
    e.preventDefault();
    const pos = { clientX: e.clientX, clientY: e.clientY, preventDefault() {} };
    const others = await core.siblingWindows(self);
    const items: MenuEntry[] = [
      { type: "label", key: "l", label: "Envoyer vers la fenêtre…" },
      ...others.map((w): MenuEntry => ({ type: "item", key: w, label: w, onSelect: () => void core.movePanel(id, self, w, null) })),
      {
        type: "item",
        key: "new",
        label: "Nouvelle fenêtre",
        onSelect: async () => {
          const w = await core.newWindow(self);
          await core.movePanel(id, self, w, null);
        },
      },
    ];
    menu.open(pos, items);
  };

  const closeTab = () => closePanelSafely(self, { id, title: props.api.title, close: () => props.api.close() }, dialogs);

  return (
    <>
      <DockviewDefaultTab {...props} onContextMenu={onContextMenu} closeActionOverride={() => void closeTab()} />
      {menu.element}
    </>
  );
}
