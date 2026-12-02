import { Files, Settings2, SquareTerminal } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { useShortcutLabel } from "./shortcuts";

const active = "bg-accent-muted text-accent hover:bg-accent-muted hover:text-accent";

/** Activity bar (48 px, design jet-01). Phase 1 shows only what exists: the explorer, a new terminal, and
 * settings at the bottom. Search, Git, run, agents, databases, Docker, SSH and plugins arrive with their phases. */
export function ActivityBar({ filesActive, onFiles, onTerminal, onSettings }: { filesActive: boolean; onFiles: () => void; onTerminal: () => void; onSettings: () => void }) {
  const label = useShortcutLabel();
  return (
    <nav aria-label="Activités" className="flex w-12 shrink-0 flex-col items-center gap-1 rounded-lg border border-border bg-surface py-2 shadow-float">
      <Tooltip label="Explorateur" side="right">
        <IconButton aria-label="Explorateur" aria-pressed={filesActive} onClick={onFiles} className={filesActive ? active : ""}>
          <Files size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Nouveau terminal" shortcut={label("newTerminal")} side="right">
        <IconButton aria-label="Nouveau terminal" onClick={onTerminal}>
          <SquareTerminal size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <div className="flex-1" />
      <Tooltip label="Réglages" shortcut={label("settings")} side="right">
        <IconButton aria-label="Réglages" onClick={onSettings}>
          <Settings2 size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
    </nav>
  );
}
