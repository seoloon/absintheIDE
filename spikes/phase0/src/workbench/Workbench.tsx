import { useState } from "react";
import { DockviewReact, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { DockContext, absintheTheme } from "./dock";
import type { DockviewApi } from "dockview-react";

function Welcome(props: IDockviewPanelProps<{ text: string }>) {
  return <div className="p-4 text-sm text-text-muted">{props.params.text}</div>;
}

const components = { welcome: Welcome };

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
    setApi(e.api);
  };

  return (
    <DockContext.Provider value={api}>
      <DockviewReact className="h-full" theme={absintheTheme} dndStrategy="html5" components={components} onReady={onReady} />
    </DockContext.Provider>
  );
}
