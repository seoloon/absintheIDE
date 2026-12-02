import { AppWindow, FolderOpen, SquareTerminal } from "lucide-react";
import { IconButton, useDialogs } from "@coresys/cscl-ui";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { core } from "../lib/core";
import { ThemeToggle } from "./ThemeToggle";
import { useWorkbench } from "./context";
import { chooseAndOpenProject } from "./openProject";

export function Toolbar() {
  const { windowLabel, workspace, dock } = useWorkbench();
  const dialogs = useDialogs();
  // Give the keyboard back to the active panel: a focused toolbar button would swallow typed spaces.
  const refocus = () => (dock?.activePanel?.view.content.element.querySelector("[tabindex],textarea,input") as HTMLElement | null)?.focus();

  return (
    <div className="flex items-stretch">
      <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-1">
        <ThemeToggle />
        <IconButton aria-label="Ouvrir un dossier" onClick={async () => { await chooseAndOpenProject(windowLabel, true, dialogs); refocus(); }}>
          <FolderOpen size={16} />
        </IconButton>
        <IconButton aria-label="Nouveau terminal" onClick={async () => { const p = await core.openTerminal(windowLabel); dock?.getPanel(p.id)?.api.setActive(); }}>
          <SquareTerminal size={16} />
        </IconButton>
        <IconButton aria-label="Nouvelle fenêtre" onClick={() => void core.newWindow(windowLabel)}>
          <AppWindow size={16} />
        </IconButton>
        <span data-tauri-drag-region className="ml-2 truncate text-xs text-text-muted" title={workspace.root}>
          {workspace.name}
        </span>
      </div>
      <TitleBar />
    </div>
  );
}
