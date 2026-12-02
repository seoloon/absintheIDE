import { useEffect, useState } from "react";
import { DockviewReact, type DockviewApi, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { DockContext, absintheTheme } from "./dock";
import { EditorPanel } from "../panels/EditorPanel";
import { TerminalPanel } from "../panels/TerminalPanel";
import { Toolbar } from "./Toolbar";
import { Tab } from "../dock/Tab";
import { bindWindow } from "../dock/sync";
import { bindCrossWindowDnd } from "../dock/crossWindowDnd";
import type { PanelInfo } from "../dock/types";

function Welcome(_: IDockviewPanelProps<{ info: PanelInfo }>) {
  return (
    <div className="p-4 text-sm text-text-muted">
      Ouvrez un fichier ou un terminal depuis la barre du haut. Clic droit sur un onglet pour l’envoyer vers une autre fenêtre.
    </div>
  );
}

const components = { welcome: Welcome, editor: EditorPanel, terminal: TerminalPanel };

export function Workbench({ windowLabel }: { windowLabel: string }) {
  const [api, setApi] = useState<DockviewApi | null>(null);
  useEffect(() => {
    if (!api) return;
    const unbind = [bindWindow(api, windowLabel), bindCrossWindowDnd(api, windowLabel)];
    return () => unbind.forEach((u) => u());
  }, [api, windowLabel]);

  return (
    <DockContext.Provider value={api}>
      <div className="flex h-full flex-col">
        <Toolbar windowLabel={windowLabel} />
        <div className="min-h-0 flex-1 p-3">
          <DockviewReact
            className="h-full"
            theme={absintheTheme}
            dndStrategy="html5"
            components={components}
            defaultTabComponent={Tab}
            onReady={(e: DockviewReadyEvent) => {
              if (import.meta.env.DEV) Object.assign((window as any).__spike ?? {}, { dock: e.api });
              setApi(e.api);
            }}
          />
        </div>
      </div>
    </DockContext.Provider>
  );
}
