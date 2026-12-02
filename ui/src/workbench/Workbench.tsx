import { useEffect, useMemo, useState } from "react";
import { DockviewReact, type DockviewApi, type DockviewReadyEvent, type IDockviewPanelProps } from "dockview-react";
import { useDialogs } from "@coresys/cscl-ui";
import { core, onCore, type WindowInfo, type WorkspaceInfo } from "../lib/core";
import { Tab } from "../dock/Tab";
import { bindWindow } from "../dock/sync";
import { bindCrossWindowDnd } from "../dock/crossWindowDnd";
import { FileTree } from "../files/FileTree";
import { EditorPanel, bindDocStatus } from "../editor/EditorPanel";
import { TerminalPanel } from "../terminal/TerminalPanel";
import { Toolbar } from "./Toolbar";
import { absintheTheme, WorkbenchContext, type WorkbenchValue } from "./context";
import { chooseAndOpenProject, confirmLoss } from "./openProject";
import { closePanelSafely } from "../dock/closePanel";
import { isMac, matchShortcut } from "./keymap";

function Welcome(_: IDockviewPanelProps) {
  return (
    <div className="p-4 text-sm leading-relaxed text-text-muted">
      Ouvrez un fichier depuis l’arborescence. Glissez un onglet vers une autre fenêtre ou sur le bureau pour le détacher ;
      clic droit sur un onglet pour l’envoyer vers une autre fenêtre.
    </div>
  );
}

const components = { welcome: Welcome, files: FileTree, editor: EditorPanel, terminal: TerminalPanel };

export function Workbench({ info, workspace }: { info: WindowInfo; workspace: WorkspaceInfo }) {
  const [api, setApi] = useState<DockviewApi | null>(null);
  const dialogs = useDialogs();
  const windowLabel = info.label;

  useEffect(() => {
    if (!api) return;
    const unbind = [bindWindow(api, windowLabel, info.dock), bindCrossWindowDnd(api, windowLabel), bindDocStatus(windowLabel)];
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

  // Global shortcuts. Save and find inside an editor are CodeMirror's own.
  useEffect(() => {
    if (!api) return;
    const onKey = (e: KeyboardEvent) => {
      const id = matchShortcut(e, isMac);
      if (!id) return;
      const inEditor = (e.target as HTMLElement | null)?.closest?.(".cm-editor");
      if ((id === "save" || id === "find") && inEditor) return;
      e.preventDefault();
      const panels = api.panels;
      const active = api.activePanel;
      switch (id) {
        case "closeTab":
          if (active) void closePanelSafely(windowLabel, { id: active.id, title: active.api.title, close: () => active.api.close() }, dialogs);
          break;
        case "nextTab":
        case "prevTab": {
          const group = active?.group;
          const tabs = group?.panels ?? panels;
          if (!tabs.length) break;
          const i = active ? tabs.indexOf(active) : -1;
          const next = tabs[(i + (id === "nextTab" ? 1 : -1) + tabs.length) % tabs.length];
          next.api.setActive();
          break;
        }
        case "newTerminal":
          void core.openTerminal(windowLabel).then((p) => api.getPanel(p.id)?.api.setActive());
          break;
        case "newWindow":
          void core.newWindow(windowLabel);
          break;
        case "openProject":
          void chooseAndOpenProject(windowLabel, true, dialogs);
          break;
        case "save":
        case "find":
          break; // only meaningful inside an editor
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [api, dialogs, windowLabel]);

  const value = useMemo<WorkbenchValue>(
    () => ({
      windowLabel,
      workspace,
      dock: api,
      openFile: (path) => {
        core.openFile(windowLabel, path).then(
          (p) => api?.getPanel(p.id)?.api.setActive(),
          (e) => void dialogs.confirm({ title: "Impossible d'ouvrir le fichier", body: String(e), confirmLabel: "Fermer", destructive: false }),
        );
      },
    }),
    [api, dialogs, windowLabel, workspace],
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
