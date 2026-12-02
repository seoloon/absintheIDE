import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { DockviewDefaultTab, type IDockviewPanelHeaderProps } from "dockview-react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";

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

  // Never lose unsaved edits silently: ask when this tab is the last editor of a modified document.
  const closeTab = async () => {
    if (await core.panelCloseRisk(self, id)) {
      const ok = await dialogs.confirm({ title: `Fermer « ${props.api.title?.replace(/ ●$/, "")} » sans enregistrer ?`, body: "Les modifications non enregistrées seront perdues.", confirmLabel: "Fermer sans enregistrer" });
      if (ok !== true) return;
    }
    props.api.close();
  };

  return (
    <>
      <DockviewDefaultTab {...props} onContextMenu={onContextMenu} closeActionOverride={() => void closeTab()} />
      {menu.element}
    </>
  );
}
