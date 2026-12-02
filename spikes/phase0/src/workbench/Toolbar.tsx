import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Activity, AppWindow, FileCode, SquareTerminal } from "lucide-react";
import { reportFrameGap } from "../lib/frameGap";
import { IconButton } from "@coresys/cscl-ui";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { ThemeToggle } from "./ThemeToggle";

export function Toolbar({ windowLabel }: { windowLabel: string }) {
  const [gap, setGap] = useState<number | null>(null);
  const openFile = async () => {
    const path = await open({ multiple: false, directory: false });
    if (path) await invoke("add_panel", { window: windowLabel, kind: { type: "editor", path } });
  };
  const newTerminal = async () => {
    const termId = await invoke<number>("spawn_terminal", { cols: 80, rows: 24 });
    await invoke("add_panel", { window: windowLabel, kind: { type: "terminal", termId } });
  };
  return (
    <div className="flex items-stretch">
      <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-1">
        <ThemeToggle />
        <IconButton aria-label="Ouvrir un fichier" onClick={openFile}><FileCode size={16} /></IconButton>
        <IconButton aria-label="Nouveau terminal" onClick={newTerminal}><SquareTerminal size={16} /></IconButton>
        <IconButton aria-label="Nouvelle fenÃªtre" onClick={() => void invoke("new_window", { x: null, y: null })}><AppWindow size={16} /></IconButton>
        <IconButton aria-label="Rapport : plus long gel d'image" onClick={async () => setGap(await reportFrameGap())}><Activity size={16} /></IconButton>
        <span data-tauri-drag-region className="ml-2 text-xs text-text-muted">
          {windowLabel}
          {gap !== null && ` · gel max ${gap.toFixed(0)} ms`}
        </span>
      </div>
      <TitleBar />
    </div>
  );
}
