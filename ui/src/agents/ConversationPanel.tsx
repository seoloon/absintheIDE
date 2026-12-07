import { useEffect, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { GitBranch, GitFork, Pencil, Plus, Sparkles, Square, SquareArrowOutUpRight, X } from "lucide-react";
import { DropdownMenu, IconButton, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { pathToUri } from "../lib/paths";
import { Tooltip } from "../lib/Tooltip";
import { PanelHeading } from "../dock/PanelHeading";
import { detachPanel } from "../dock/GroupActions";
import { editorCommands } from "../editor/commands";
import { viewFor } from "../lsp/workspace";
import { useWorkbench } from "../workbench/context";
import { showDiff, startSession } from "./actions";
import { AgentBadge } from "./AgentBadge";
import {
  agentName, conversationOf, ensureHistory, openSessions, selectSession, takeCompose, useAgents, useAgentSpecs, useSelectedSession,
  type SessionInfo,
} from "./agentsStore";
import { ChangesCard } from "./ChangesCard";
import { Composer, type EditorContext } from "./Composer";
import type { Chip } from "./contextChips";
import { MessageList } from "./MessageList";
import { PermissionCard } from "./PermissionCard";
import { PlanColumn } from "./PlanColumn";
import { SessionHeader } from "./SessionHeader";
import { closeSession, continueInNewSession } from "./sessionActions";
import { tr } from "../lib/i18n.ts";

/** A session's dot (jet-01 Main): waiting for the user, working, or stopped short. */
function dotColor(s: SessionInfo): string {
  switch (s.state.state) {
    case "permission": return "var(--color-accent-2)";
    case "starting":
    case "running": return "var(--color-accent)";
    case "interrupted":
    case "error": return "var(--color-danger)";
    default: return "var(--color-text-muted)";
  }
}
const STATE_LABEL: Record<SessionInfo["state"]["state"], string> = {
  starting: tr("conversationPanel.starting"), ready: tr("conversationPanel.ready"), running: tr("conversationPanel.working"), permission: tr("conversationPanel.waiting_for_permission"), finished: tr("status.closed"), interrupted: tr("status.interrupted"), error: tr("status.error"),
};

/** « 12 min » since the session started. */
function age(created: number, now: number): string {
  const min = Math.max(0, Math.floor((now - created) / 60_000));
  return min < 60 ? `${min} min` : min < 24 * 60 ? `${Math.floor(min / 60)} h` : tr("age.days", { n: Math.floor(min / 1440) });
}

/** The panel's width from which it shows the header and the plan column. */
const WIDE = 560;
/** The plan column (260 px) only when it leaves the conversation room: below this the conversation keeps the whole width. */
const WITH_PLAN = 800;
const remembered = (panel: string) => localStorage.getItem(`absinthe.agents.session.${panel}`);

/** « Agents » (jet-01 Main, right column): the project's sessions as tabs (a dot for their state), « + » (choose the
 * agent), « Détacher »; « worktree · agent/<nom> · 12 min »; the conversation, the proposals card, the permission
 * cards; the composer. Every window of the project shows the same sessions (the core holds them). Its tabs are the
 * panel's heading (no dock tab strip, like « Historique »). */
export function ConversationPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace, dock, openFile } = useWorkbench();
  const state = useAgents();
  const specs = useAgentSpecs();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const panelId = props.api.id;
  const sessions = openSessions(state);
  const selected = useSelectedSession() ?? remembered(panelId);
  const empty = state.listed !== null && !sessions.length; // listed: the core's sessions read
  // « Demander à l’agent » with no session: nothing to ask it in; not kept for a session started much later.
  useEffect(() => {
    if (empty) takeCompose();
  });
  const current = sessions.find((s) => s.id === selected) ?? sessions[sessions.length - 1];
  const [now, setNow] = useState(Date.now());
  // Wide (the « Agents » layout, jet-01): the session's header and the plan column; narrow: the tabs (jet-01 Main).
  const root = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  const [withPlan, setWithPlan] = useState(false);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => { setWide(e.contentRect.width >= WIDE); setWithPlan(e.contentRect.width >= WITH_PLAN); });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => { if (current) ensureHistory(current.id); }, [current?.id]);
  useEffect(() => { if (current) localStorage.setItem(`absinthe.agents.session.${panelId}`, current.id); }, [current?.id, panelId]);
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), 30_000); return () => clearInterval(t); }, []);

  // The editor the user last worked in (the panel takes the focus when the composer is used).
  const lastEditor = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (!dock) return;
    const take = () => {
      const p = dock.activePanel;
      if (p && editorCommands(p.id)) lastEditor.current = p.id;
    };
    if (!lastEditor.current) lastEditor.current = dock.panels.find((p) => p.api.isVisible && editorCommands(p.id))?.id;
    take();
    const sub = dock.onDidActivePanelChange(take);
    return () => sub.dispose();
  }, [dock]);
  const editorContext: EditorContext = () => {
    const active = dock?.activePanel;
    if (active && editorCommands(active.id)) lastEditor.current = active.id;
    const id = lastEditor.current;
    const panel = id ? dock?.getPanel(id) : undefined;
    const path = (panel?.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind.path;
    if (!panel || !path) return [];
    const chips: Chip[] = [{ kind: "file", path }];
    const view = editorCommands(id)?.view;
    const sel = view?.state.selection.main;
    if (view && sel && !sel.empty) {
      const doc = view.state.doc;
      chips.push({ kind: "selection", path, from: doc.lineAt(sel.from).number, to: doc.lineAt(sel.to).number, text: view.state.sliceDoc(sel.from, sel.to) });
    }
    return chips;
  };

  /** A path of a tool call: in the session copy or relative to it, opened in the project. */
  const openLocation = (path: string, line?: number) => {
    if (!current) return;
    const copy = current.copy.root.replace(/[\\/]+$/, "");
    const sep = workspace.root.includes("\\") ? "\\" : "/";
    // In the copy: its root then a separator (`…\agent-a` is not the root of `…\agent-ab\x.rs`).
    const inCopy = path.toLowerCase().startsWith(copy.toLowerCase()) && /^([\\/]|$)/.test(path.slice(copy.length));
    const inside = inCopy ? path.slice(copy.length).replace(/^[\\/]/, "") : /^([a-z]:|[\\/])/i.test(path) ? null : path;
    const target = inside === null ? path : `${workspace.root}${sep}${inside.replace(/[\\/]/g, sep)}`;
    // A file the session created or changed and that is not accepted yet: its proposal is what there is to read (a
    // created file does not exist in the project), in the review, where it can be accepted or rejected.
    const proposed = inside !== null && files.find((f) => f.path === inside.replace(/\\/g, "/"));
    if (proposed) {
      void showDiff(windowLabel, current.id, proposed.path).then((id) => dock?.getPanel(id)?.api.setActive()).catch(fail);
      return;
    }
    openFile(target);
    if (line != null) void viewFor(pathToUri(target), 10_000).then((v) => {
      if (!v) return;
      const at = v.state.doc.line(Math.min(Math.max(1, line), v.state.doc.lines)).from;
      v.focus();
      v.dispatch({ selection: { anchor: at }, scrollIntoView: true });
    });
  };

  const newItems: MenuEntry[] = specs.length
    ? specs.map((s) => ({ type: "item", icon: Sparkles, key: s.id, label: s.name, onSelect: () => void startSession(dialogs, workspace.id, s.id) }))
    : [{ type: "label", key: "none", label: tr("conversationPanel.no_agent_in_the_table") }];
  const detach = () => void detachPanel(windowLabel, panelId).catch(fail);

  const tabMenu = (e: React.MouseEvent, s: SessionInfo) => menu.open(e, [
    {
      type: "item", icon: Pencil, key: "rename", label: tr("conversationPanel.rename"),
      onSelect: () => void dialogs.prompt({ title: tr("conversationPanel.rename_session"), label: tr("conversationPanel.title"), initialValue: s.title, confirmLabel: tr("conversationPanel.rename_2") })
        .then((t) => { if (t) return core.sessionRename(s.id, t); }).catch(fail),
    },
    { type: "item", icon: SquareArrowOutUpRight, key: "detach", label: tr("conversationPanel.detach_to_a_new_window"), onSelect: () => { selectSession(s.id); localStorage.setItem(`absinthe.agents.session.${panelId}`, s.id); detach(); } },
    { type: "item", icon: Square, key: "stop", label: tr("conversationPanel.stop"), disabled: s.pid === null, onSelect: () => void core.sessionStop(s.id).catch(fail) },
    { type: "separator", key: "s" },
    { type: "item", icon: GitFork, key: "continue", label: tr("conversationPanel.new_session_with_this_context"), onSelect: () => void continueInNewSession(dialogs, fail, s, () => {}) },
    { type: "item", icon: X, key: "close", label: tr("conversationPanel.close_session"), danger: true, onSelect: () => void closeSession(dialogs, fail, s) },
  ]);

  const conversation = current ? conversationOf(current.id) : null;
  const files = current ? state.changes[current.id] ?? [] : [];
  const branch = current?.copy.kind.type === "worktree" ? current.copy.kind.branch : null;
  const heading = "flex h-9 shrink-0 items-center border-b border-border pl-1 pr-1.5";
  return (
    <div ref={root} className="flex h-full flex-col bg-surface" data-agent-session={current?.id}>
      {wide && current ? (
        <PanelHeading panel={props} className="shrink-0"><SessionHeader s={current} onDetach={detach} /></PanelHeading>
      ) : (
      <PanelHeading panel={props} className={heading}>
        <div role="tablist" aria-label={tr("conversationPanel.agent_sessions")} className="flex min-w-0 flex-1 no-scrollbar overflow-x-auto">
          {sessions.map((s) => {
            const on = s.id === current?.id;
            return (
              <button
                key={s.id}
                type="button"
                role="tab"
                aria-selected={on}
                title={`${s.title} · ${agentName(s.agent)} · ${STATE_LABEL[s.state.state]}`}
                onClick={() => selectSession(s.id)}
                onContextMenu={(e) => tabMenu(e, s)}
                className={`flex h-9 shrink-0 items-center gap-2 whitespace-nowrap border-b-2 px-3 text-[12.5px] ${on ? "border-accent text-text" : "border-transparent text-text-muted hover:text-text"}`}
              >
                <span className="size-[7px] shrink-0 rounded-full" style={{ background: dotColor(s) }} />
                <span className="max-w-[140px] truncate">{s.title === "Nouvelle session" ? agentName(s.agent) : s.title}</span>
              </button>
            );
          })}
        </div>
        <DropdownMenu
          items={newItems}
          align="end"
          trigger={(open) => (
            <Tooltip label={tr("conversationPanel.new_session")}>
              <IconButton aria-label={tr("conversationPanel.new_session")} size="sm" variant="ghost" onClick={open}><Plus size={16} strokeWidth={1.75} /></IconButton>
            </Tooltip>
          )}
        />
        <Tooltip label={tr("conversationPanel.detach_to_a_new_window")}>
          <IconButton aria-label={tr("conversationPanel.detach_to_a_new_window")} size="sm" variant="ghost" onClick={detach}><SquareArrowOutUpRight size={16} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </PanelHeading>
      )}
      {current && conversation ? (
        <div className="flex min-h-0 flex-1">
          <div className="flex min-w-0 flex-1 flex-col">
          {!wide && <div className="flex shrink-0 items-center gap-1.5 border-b border-border px-3 py-2 text-[11.5px] text-text-muted">
            <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />
            <span className="min-w-0 truncate font-mono" title={current.copy.root}>{branch ? `worktree · ${branch}` : tr("conversationPanel.session_copy")}</span>
            <span className="flex-1" />
            <span className="shrink-0">{age(current.created, now)}</span>
          </div>}
          <MessageList
            session={current.id}
            conversation={conversation}
            openLocation={openLocation}
            after={(
              <>
                {files.length > 0 && <ChangesCard session={current.id} files={files} />}
                {current.pendingPermissions.map((p) => <PermissionCard key={JSON.stringify(p.request)} session={current} permission={p} />)}
                {(current.state.state === "interrupted" || current.state.state === "error") && (
                  <p className="text-[11.5px] text-danger">{current.state.state === "interrupted" ? tr("conversationPanel.session_interrupted", { reason: current.state.reason }) : current.state.message}</p>
                )}
              </>
            )}
          />
          <Composer key={current.id} session={current} commands={conversation.commands} editorContext={editorContext} />
          </div>
          {withPlan && (
            <PlanColumn plan={conversation.plan} files={files} onReview={() => files[0] && void showDiff(windowLabel, current.id, files[0].path).then((id) => dock?.getPanel(id)?.api.setActive()).catch(fail)} />
          )}
        </div>
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
          <p className="text-[12.5px] text-text-muted">{tr("conversationPanel.no_agent_session_in_this")}</p>
          <div className="flex flex-col gap-1.5">
            {specs.map((s) => (
              <button key={s.id} type="button" onClick={() => void startSession(dialogs, workspace.id, s.id)} className="inline-flex h-8 items-center gap-2 rounded-lg border border-border bg-surface-raised px-3 text-[12px] text-text hover:bg-surface-hover">
                <AgentBadge agent={s.id} />{tr("conversationPanel.new_session")}{" "}{s.name}
              </button>
            ))}
          </div>
        </div>
      )}
      {menu.element}
    </div>
  );
}
