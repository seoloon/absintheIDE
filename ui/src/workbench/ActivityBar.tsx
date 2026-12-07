import { Container, Database, Files, GitBranch, Package, Play, Route, Search, Settings2, Sparkles, SquareTerminal } from "lucide-react";
import { IconButton } from "@coresys/cscl-ui";
import { toolDrag } from "../dock/toolDnd";
import { Tooltip } from "../lib/Tooltip";
import { useShortcutLabel } from "./shortcuts";
import { useGit } from "../git/gitStore";
import { badgeCount, pendingPermissions, useAgents } from "../agents/agentsStore";
import { tr, trn } from "../lib/i18n.ts";

/** Thin rule between groups of the bar (jet-01: 20 × 1 px, border colour). */
const Separator = () => <span aria-hidden className="my-1 h-px w-5 shrink-0 bg-border" />;

const active = "bg-accent-muted text-accent hover:bg-accent-muted hover:text-accent";

/** Activity bar (48 px, design jet-01). Shows only what exists, in groups split by a rule: explorer, search and Git
 * (with its number of changes) | dependencies and Next.js routes | run and debug, new terminal | the agents
 * (permissions waiting and files to review); settings at the bottom. Each icon but settings can be dragged onto the
 * dock: its panel opens (or moves) there. Databases, Docker, SSH and plugins arrive with their phases. */
export function ActivityBar({ filesActive, searchActive, gitActive, depsActive, dockerActive, dbActive, routesActive, debugActive, agentsActive, onFiles, onSearch, onGit, onDeps, onDocker, onDb, onRoutes, onDebug, onAgents, onTerminal, onSettings }: {
  filesActive: boolean; searchActive: boolean; gitActive: boolean; depsActive: boolean; dockerActive: boolean; dbActive: boolean; routesActive: boolean; debugActive: boolean; agentsActive: boolean;
  onFiles: () => void; onSearch: () => void; onGit: () => void; onDeps: () => void; onDocker: () => void; onDb: () => void; onRoutes: () => void; onDebug: () => void; onAgents: () => void; onTerminal: () => void; onSettings: () => void;
}) {
  const label = useShortcutLabel();
  const changes = useGit().info?.status?.entries.length ?? 0;
  const gitLabel = changes ? `Git, ${trn("count.change", changes)}` : "Git";
  const agents = useAgents();
  const waiting = pendingPermissions(agents).length;
  const toReview = badgeCount(agents) - waiting;
  const agentsLabel = ["Agents", waiting && trn("count.request_waiting", waiting), toReview && trn("activityBar.to_review", toReview)].filter(Boolean).join(", ");
  return (
    <nav aria-label={tr("activityBar.activities")} className="flex w-12 shrink-0 flex-col items-center gap-1 rounded-lg border border-border bg-surface py-2 shadow-float">
      <Tooltip label={tr("activityBar.explorer")} side="right">
        <IconButton aria-label={tr("activityBar.explorer")} {...toolDrag("files")} aria-pressed={filesActive} onClick={onFiles} className={filesActive ? active : ""}>
          <Files size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={tr("activityBar.search_in_project")} shortcut={label("searchPanel")} side="right">
        <IconButton aria-label={tr("activityBar.search_in_project")} {...toolDrag("search")} aria-pressed={searchActive} onClick={onSearch} className={searchActive ? active : ""}>
          <Search size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={gitLabel} shortcut={label("gitPanel")} side="right">
        <IconButton aria-label={gitLabel} {...toolDrag("git")} aria-pressed={gitActive} onClick={onGit} className={`relative ${gitActive ? active : ""}`}>
          <GitBranch size={20} strokeWidth={1.75} />
          {changes > 0 && (
            <span className="absolute right-[3px] top-[3px] flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-accent px-[3px] text-[9px] font-semibold text-bg">
              {changes > 99 ? "99+" : changes}
            </span>
          )}
        </IconButton>
      </Tooltip>
      <Separator />
      <Tooltip label={tr("activityBar.dependencies")} shortcut={label("depsPanel")} side="right">
        <IconButton aria-label={tr("activityBar.dependencies")} {...toolDrag("dependencies")} aria-pressed={depsActive} onClick={onDeps} className={depsActive ? active : ""}>
          <Package size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={tr("activityBar.databases")} shortcut={label("dbPanel")} side="right">
        <IconButton aria-label={tr("activityBar.databases")} {...toolDrag("dbExplorer")} aria-pressed={dbActive} onClick={onDb} className={dbActive ? active : ""}>
          <Database size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label="Docker" shortcut={label("dockerPanel")} side="right">
        <IconButton aria-label="Docker" {...toolDrag("docker")} aria-pressed={dockerActive} onClick={onDocker} className={dockerActive ? active : ""}>
          <Container size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={tr("activityBar.next_js_routes")} side="right">
        <IconButton aria-label={tr("activityBar.next_js_routes")} {...toolDrag("routes")} aria-pressed={routesActive} onClick={onRoutes} className={routesActive ? active : ""}>
          <Route size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Separator />
      <Tooltip label={tr("activityBar.run_and_debug")} side="right">
        <IconButton aria-label={tr("activityBar.run_and_debug")} {...toolDrag("debug")} aria-pressed={debugActive} onClick={onDebug} className={debugActive ? active : ""}>
          <Play size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Tooltip label={tr("activityBar.new_terminal")} shortcut={label("newTerminal")} side="right">
        <IconButton aria-label={tr("activityBar.new_terminal")} {...toolDrag("terminal")} onClick={onTerminal}>
          <SquareTerminal size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
      <Separator />
      <Tooltip label={agentsLabel} shortcut={label("agentsDashboard")} side="right">
        <IconButton aria-label={agentsLabel} {...toolDrag("agentConversation")} aria-pressed={agentsActive} onClick={onAgents} className={`relative ${agentsActive ? active : ""}`}>
          <Sparkles size={20} strokeWidth={1.75} />
          {waiting + toReview > 0 && (
            <span className={`absolute right-[3px] top-[3px] flex h-3.5 min-w-3.5 items-center justify-center rounded-full px-[3px] text-[9px] font-semibold text-bg ${waiting ? "bg-accent-2" : "bg-accent"}`}>
              {waiting + toReview > 99 ? "99+" : waiting + toReview}
            </span>
          )}
        </IconButton>
      </Tooltip>
      <div className="flex-1" />
      <Tooltip label={tr("activityBar.settings")} shortcut={label("settings")} side="right">
        <IconButton aria-label={tr("activityBar.settings")} onClick={onSettings}>
          <Settings2 size={20} strokeWidth={1.75} />
        </IconButton>
      </Tooltip>
    </nav>
  );
}
