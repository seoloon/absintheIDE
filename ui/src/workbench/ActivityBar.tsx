import { useSyncExternalStore } from "react";
import { Files, Settings2, SquareTerminal } from "lucide-react";
import { DropdownMenu, IconButton, Tooltip, type MenuEntry } from "@coresys/cscl-ui";
import { setThemePref, subscribeTheme, themePref, type ThemePref } from "../lib/theme";

/** Activity bar (48 px, design jet-01). Phase 1: only what exists — the project tree and terminals;
 * search, Git, run, agents, databases, Docker and SSH arrive with their phases. */
export function ActivityBar({ filesActive, onFiles, onTerminal }: { filesActive: boolean; onFiles: () => void; onTerminal: () => void }) {
  const pref = useSyncExternalStore(subscribeTheme, themePref);
  const themes: Array<[ThemePref, string]> = [["dark", "Sombre"], ["light", "Clair"], ["system", "Système"]];
  const settings: MenuEntry[] = [
    { type: "label", key: "t", label: "Thème" },
    ...themes.map(([value, label]): MenuEntry => ({ type: "checkbox-item", key: value, label, checked: pref === value, onSelect: () => setThemePref(value) })),
  ];

  return (
    <nav aria-label="Activités" className="flex w-12 shrink-0 flex-col items-center gap-1 rounded-lg border border-border bg-surface py-2 shadow-float">
      <Tooltip label="Fichiers">
        <IconButton
          aria-label="Fichiers"
          aria-pressed={filesActive}
          onClick={onFiles}
          className={filesActive ? "bg-accent-muted text-accent hover:bg-accent-muted hover:text-accent" : ""}
        >
          <Files size={18} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Nouveau terminal" shortcut="Ctrl+`">
        <IconButton aria-label="Nouveau terminal" onClick={onTerminal}>
          <SquareTerminal size={18} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <div className="flex-1" />
      <DropdownMenu
        items={settings}
        align="start"
        trigger={(open) => (
          <IconButton aria-label="Réglages" onClick={open}>
            <Settings2 size={18} strokeWidth={1.75} />
          </IconButton>
        )}
      />
    </nav>
  );
}
