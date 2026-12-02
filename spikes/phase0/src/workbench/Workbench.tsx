import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { DockviewReact, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { DockContext, absintheTheme } from "./dock";
import type { DockviewApi } from "dockview-react";
import { EditorPanel } from "../panels/EditorPanel";
import { Toolbar } from "./Toolbar";

function Welcome(props: IDockviewPanelProps<{ text: string }>) {
  return <div className="p-4 text-sm text-text-muted">{props.params.text}</div>;
}

const components = { welcome: Welcome, editor: EditorPanel };

export function Workbench({ windowLabel }: { windowLabel: string }) {
  const [api, setApi] = useState<DockviewApi | null>(null);

  const onReady = (e: DockviewReadyEvent) => {
    // shortcut: hard-coded initial layout, replaced by the core registry in Task 5.
    e.api.addPanel({ id: "w1", component: "welcome", title: "Bienvenue", params: { text: `Fenêtre ${windowLabel}` } });
    e.api.addPanel({
      id: "w2",
      component: "welcome",
      title: "Bienvenue 2",
      params: { text: "Glissez les onglets pour réorganiser." },
      position: { referencePanel: "w1", direction: "right" },
    });
    if (windowLabel === "main") {
      void invoke<string[]>("startup_files").then((paths) =>
        paths.forEach((path, i) =>
          e.api.addPanel({ id: `startup-${i}`, component: "editor", title: path.split(/[\\/]/).pop()!, params: { path } }),
        ),
      );
    }
    setApi(e.api);
  };

  return (
    <DockContext.Provider value={api}>
      <div className="flex h-full flex-col">
        <Toolbar />
        <div className="min-h-0 flex-1 p-3">
          <DockviewReact className="h-full" theme={absintheTheme} dndStrategy="html5" components={components} onReady={onReady} />
        </div>
      </div>
    </DockContext.Provider>
  );
}
