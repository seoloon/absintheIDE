import { useEffect, useMemo, useState } from "react";
import { DockviewReact, type DockviewApi, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { useDialogs } from "@coresys/cscl-ui";
import { core, onCore, type WindowInfo, type WorkspaceInfo } from "../lib/core";
import { Tab } from "../dock/Tab";
import { bindWindow } from "../dock/sync";
import { bindCrossWindowDnd } from "../dock/crossWindowDnd";
import { FileTree } from "../files/FileTree";
import { Toolbar } from "./Toolbar";
import { absintheTheme, WorkbenchContext, type WorkbenchValue } from "./context";
import { confirmLoss } from "./openProject";

function Welcome(_: IDockviewPanelProps) {
  return (
    <div className="p-4 text-sm leading-relaxed text-text-muted">
      Ouvrez un fichier depuis l’arborescence. Glissez un onglet vers une autre fenêtre ou sur le bureau pour le détacher ;
      clic droit sur un onglet pour l’envoyer vers une autre fenêtre.
    </div>
  );
}

const components = { welcome: Welcome, files: FileTree };

export function Workbench({ info, workspace }: { info: WindowInfo; workspace: WorkspaceInfo }) {
  const [api, setApi] = useState<DockviewApi | null>(null);
  const dialogs = useDialogs();
  const windowLabel = info.label;

  useEffect(() => {
    if (!api) return;
    const unbind = [bindWindow(api, windowLabel, info.dock), bindCrossWindowDnd(api, windowLabel)];
    return () => unbind.forEach((u) => u());
  }, [api, windowLabel, info.dock]);

  // The core asks before closing a project that would lose work.
  useEffect(() => {
    const off = onCore(windowLabel, async (e) => {
      if (e.type !== "confirmClose") return;
      if (await confirmLoss(dialogs, e.dirty, e.running)) await core.closeWorkspace(e.workspace, true);
    });
    return () => void off.then((f) => f());
  }, [dialogs, windowLabel]);

  const value = useMemo<WorkbenchValue>(
    () => ({
      windowLabel,
      workspace,
      dock: api,
      // shortcut: editors arrive in Task 8; until then a click only selects the file.
      openFile: () => {},
    }),
    [api, windowLabel, workspace],
  );

  return (
    <WorkbenchContext.Provider value={value}>
      <div className="flex h-full flex-col">
        <Toolbar />
        <div className="min-h-0 flex-1 p-3">
          <DockviewReact
            className="h-full"
            theme={absintheTheme}
            dndStrategy="html5"
            components={components}
            defaultTabComponent={Tab}
            onReady={(e: DockviewReadyEvent) => setApi(e.api)}
          />
        </div>
      </div>
    </WorkbenchContext.Provider>
  );
}
