import { Files, GitBranch, Package, Play, Route, Search, Settings2, SquareTerminal } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { useShortcutLabel } from "./shortcuts";
import { useGit } from "../git/gitStore";

const active = "bg-accent-muted text-accent hover:bg-accent-muted hover:text-accent";

/** Activity bar (48 px, design jet-01). Shows only what exists: the explorer, search, Git (with its number of changes),
 * the dependencies, the Next.js routes, run and debug, a new terminal, and settings at the bottom. Agents, databases, Docker, SSH and
 * plugins arrive with their phases. */
export function ActivityBar({ filesActive, searchActive, gitActive, depsActive, routesActive, debugActive, onFiles, onSearch, onGit, onDeps, onRoutes, onDebug, onTerminal, onSettings }: {
  filesActive: boolean; searchActive: boolean; gitActive: boolean; depsActive: boolean; routesActive: boolean; debugActive: boolean;
  onFiles: () => void; onSearch: () => void; onGit: () => void; onDeps: () => void; onRoutes: () => void; onDebug: () => void; onTerminal: () => void; onSettings: () => void;
}) {
  const label = useShortcutLabel();
  const changes = useGit().info?.status?.entries.length ?? 0;
  const gitLabel = changes ? `Git, ${changes} changement${changes > 1 ? "s" : ""}` : "Git";
  return (
    <nav aria-label="Activités" className="flex w-12 shrink-0 flex-col items-center gap-1 rounded-lg border border-border bg-surface py-2 shadow-float">
      <Tooltip label="Explorateur" side="right">
        <IconButton aria-label="Explorateur" aria-pressed={filesActive} onClick={onFiles} className={filesActive ? active : ""}>
          <Files size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Rechercher dans le projet" shortcut={label("searchPanel")} side="right">
        <IconButton aria-label="Rechercher dans le projet" aria-pressed={searchActive} onClick={onSearch} className={searchActive ? active : ""}>
          <Search size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={gitLabel} shortcut={label("gitPanel")} side="right">
        <IconButton aria-label={gitLabel} aria-pressed={gitActive} onClick={onGit} className={`relative ${gitActive ? active : ""}`}>
          <GitBranch size={20} strokeWidth={1.75} />
          {changes > 0 && (
            <span className="absolute right-[3px] top-[3px] flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-accent px-[3px] text-[9px] font-semibold text-bg">
              {changes > 99 ? "99+" : changes}
            </span>
          )}
        </IconButton>
      </Tooltip>
      <Tooltip label="Dépendances" shortcut={label("depsPanel")} side="right">
        <IconButton aria-label="Dépendances" aria-pressed={depsActive} onClick={onDeps} className={depsActive ? active : ""}>
          <Package size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Routes Next.js" side="right">
        <IconButton aria-label="Routes Next.js" aria-pressed={routesActive} onClick={onRoutes} className={routesActive ? active : ""}>
          <Route size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Exécuter et déboguer" side="right">
        <IconButton aria-label="Exécuter et déboguer" aria-pressed={debugActive} onClick={onDebug} className={debugActive ? active : ""}>
          <Play size={20} strokeWidth={1.75} />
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
