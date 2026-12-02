import { invoke } from "@tauri-apps/api/core";
import { getAllWebviewWindows, getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { DockviewDefaultTab, type IDockviewPanelHeaderProps } from "dockview-react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";

/** Default dockview tab + right-click "Envoyer vers la fenêtre…" (fallback B, also keyboard-free path). */
export function Tab(props: IDockviewPanelHeaderProps) {
  const menu = useContextMenu();
  const id = props.api.id;

  const onContextMenu = async (e: React.MouseEvent) => {
    e.preventDefault();
    const pos = { clientX: e.clientX, clientY: e.clientY, preventDefault() {} };
    const self = getCurrentWebviewWindow().label;
    const others = (await getAllWebviewWindows()).filter((w) => w.label !== self);
    const items: MenuEntry[] = [
      { type: "label", key: "l", label: "Envoyer vers la fenêtre…" },
      ...others.map((w): MenuEntry => ({ type: "item", key: w.label, label: w.label, onSelect: () => void invoke("move_panel", { id, to: w.label, drop: null }) })),
      { type: "item", key: "new", label: "Nouvelle fenêtre", onSelect: () => void sendToNewWindow(id) },
    ];
    menu.open(pos, items);
  };

  return (
    <>
      <DockviewDefaultTab {...props} onContextMenu={onContextMenu} />
      {menu.element}
    </>
  );
}

async function sendToNewWindow(id: string) {
  const label = await invoke<string>("new_window", { x: null, y: null });
  await invoke("move_panel", { id, to: label, drop: null });
}
