import { useEffect, useMemo, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { Eraser, FolderOpen, GitFork, Pencil, Play, Plus, Square, SquareArrowOutUpRight, X } from "lucide-react";
import { Button, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { invoke } from "@tauri-apps/api/core";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { PanelHeading } from "../dock/PanelHeading";
import { detachPanel } from "../dock/GroupActions";
import { useWorkbench } from "../workbench/context";
import { DetectedAgents } from "./DetectedAgents";
import { NewSessionDialog } from "./NewSessionDialog";
import { SessionRow } from "./SessionRow";
import { filesToReview, openSessions, selectSession, useAgents, useSelectedSession, type SessionInfo } from "./agentsStore";
import { canResume, canStop, closeSession, continueInNewSession, forgetSession, isOpen, renameSession, resumeSession, stopSession } from "./sessionActions";
import { countsOf, groupsOf, type SessionsFilter } from "./sessionsFilter";

const FILTERS: [SessionsFilter, string][] = [["all", "Toutes"], ["waiting", "En attente"], ["active", "Actives"]];
const megabytes = (bytes: number) => `${Math.round(bytes / 1e6)} Mo`;

/** « SESSIONS » (jet-01 Agents, left column): every open project's sessions, filtered, by project (this window's
 * first), each with its state; « Nouvelle »; the agents found on the machine; the memory they use. A row opens the
 * session in the conversation (another project's: its window). */
export function SessionsPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace, showPanel, dock } = useWorkbench();
  const state = useAgents();
  const latest = openSessions(state);
  const shown = useSelectedSession() ?? latest[latest.length - 1]?.id;
  // The session the conversation shows: the chosen one, else the project's latest open one.
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [filter, setFilter] = useState<SessionsFilter>("all");
  const [creating, setCreating] = useState(false);

  // The core publishes the sessions' memory while a dashboard is open (every 5 s).
  useEffect(() => {
    void invoke("agents_dashboard", { window: windowLabel, open: true }).catch(() => {});
    return () => void invoke("agents_dashboard", { window: windowLabel, open: false }).catch(() => {});
  }, [windowLabel]);

  const files = (id: string) => filesToReview(state, id);
  const here = workspace.root;
  const counts = useMemo(() => countsOf(state.all, files), [state]);
  const groups = useMemo(() => groupsOf(state.all, filter, here, files), [state, filter, here]);
  const memory = state.all.filter(isOpen).reduce((n, s) => n + s.memoryBytes, 0);

  const mine = (s: SessionInfo) => s.project === state.project;
  const open = (s: SessionInfo) => {
    if (mine(s)) { selectSession(s.id); showPanel("agentConversation"); }
    else void core.openProject(s.project, windowLabel, "newWindow").catch(fail);
  };
  const detach = (s: SessionInfo) => {
    if (!mine(s)) return open(s);
    selectSession(s.id);
    showPanel("agentConversation");
    const id = dock?.panels.find((p) => (p.params as { info?: { kind: { type: string } } } | undefined)?.info?.kind.type === "agentConversation")?.id;
    if (id) void detachPanel(windowLabel, id).catch(fail);
  };
  const onMenu = (e: React.MouseEvent, s: SessionInfo) => {
    const items: MenuEntry[] = [
      { type: "item", icon: FolderOpen, key: "open", label: mine(s) ? "Ouvrir" : "Ouvrir le projet", onSelect: () => open(s) },
      { type: "item", icon: SquareArrowOutUpRight, key: "detach", label: "Ouvrir dans une nouvelle fenêtre", onSelect: () => detach(s) },
      { type: "separator", key: "s1" },
      { type: "item", icon: Pencil, key: "rename", label: "Renommer…", onSelect: () => void renameSession(dialogs, fail, s) },
      { type: "item", icon: Square, key: "stop", label: "Arrêter", disabled: !canStop(s), onSelect: () => void stopSession(fail, s) },
      { type: "item", icon: Play, key: "resume", label: "Reprendre", disabled: !canResume(s), onSelect: () => void resumeSession(fail, s) },
      { type: "item", icon: GitFork, key: "continue", label: "Nouvelle session avec ce contexte", disabled: !mine(s), onSelect: () => void continueInNewSession(dialogs, fail, s, () => showPanel("agentConversation")) },
      { type: "separator", key: "s2" },
      isOpen(s)
        ? { type: "item", icon: X, key: "close", label: "Clore la session…", danger: true, onSelect: () => void closeSession(dialogs, fail, s) }
        : { type: "item", icon: Eraser, key: "forget", label: "Supprimer l’historique…", danger: true, onSelect: () => void forgetSession(dialogs, fail, s) },
    ];
    menu.open(e, items);
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-12 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1">Sessions</span>
        <Button size="sm" variant="secondary" onClick={() => setCreating(true)}><Plus size={14} strokeWidth={1.75} />Nouvelle</Button>
      </PanelHeading>
      <div role="radiogroup" aria-label="Filtre" className="flex shrink-0 flex-wrap gap-1 px-3 pb-2">
        {FILTERS.map(([id, label]) => (
          <button
            key={id} type="button" role="radio" aria-checked={filter === id} onClick={() => setFilter(id)}
            className={`h-7 whitespace-nowrap rounded-lg px-2.5 text-[12.5px] ${filter === id ? "bg-accent-muted font-medium text-accent" : "text-text-muted hover:bg-surface-hover hover:text-text"}`}
          >
            {label} {counts[id] > 0 && <span className="tabular-nums">{counts[id]}</span>}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-2 pb-2">
        {groups.length === 0 && <p className="px-2 py-4 text-[12.5px] text-text-muted">{state.all.length ? "Aucune session dans ce filtre." : "Aucune session. « Nouvelle » en démarre une dans ce projet."}</p>}
        {groups.map((g) => (
          <section key={g.project} className="pb-2">
            <h3 className="px-2 pb-1 pt-2 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{g.name}</h3>
            {g.sessions.map((s) => (
              <SessionRow key={s.id} s={s} files={files(s.id)} here={here} on={mine(s) && s.id === shown} onOpen={() => open(s)} onMenu={(e) => onMenu(e, s)} />
            ))}
          </section>
        ))}
      </div>
      {memory > 0 && <div className="shrink-0 px-3.5 pb-2 text-[11.5px] text-text-muted">Mémoire des sessions : {megabytes(memory)}</div>}
      <DetectedAgents />
      {menu.element}
      {creating && <NewSessionDialog workspace={workspace.id} onClose={() => setCreating(false)} onStarted={(id) => { selectSession(id); showPanel("agentConversation"); }} />}
    </div>
  );
}
