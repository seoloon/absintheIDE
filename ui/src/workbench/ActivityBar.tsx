import { Files, Settings2 } from "lucide-react";
import { IconButton, Tooltip } from "@coresys/cscl-ui";
import { isMac } from "./keymap";

const active = "bg-accent-muted text-accent hover:bg-accent-muted hover:text-accent";

/** Activity bar (48 px, design jet-01). Phase 1 shows only what exists: the explorer, and settings at the
 * bottom. Search, Git, run, agents, databases, Docker, SSH and plugins arrive with their phases. */
export function ActivityBar({ filesActive, onFiles, onSettings }: { filesActive: boolean; onFiles: () => void; onSettings: () => void }) {
  return (
    <nav aria-label="Activités" className="flex w-12 shrink-0 flex-col items-center gap-1 rounded-lg border border-border bg-surface py-2 shadow-float">
      <Tooltip label="Explorateur">
        <IconButton aria-label="Explorateur" aria-pressed={filesActive} onClick={onFiles} className={filesActive ? active : ""}>
          <Files size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <div className="flex-1" />
      <Tooltip label="Réglages" shortcut={isMac ? "⌘," : "Ctrl+,"}>
        <IconButton aria-label="Réglages" onClick={onSettings}>
          <Settings2 size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
    </nav>
  );
}
