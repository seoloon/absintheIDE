import { Eraser, GitFork, MoreHorizontal, Pencil, Play, Square, SquareArrowOutUpRight, X } from "lucide-react";
import { Button, DropdownMenu, IconButton, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { useFail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { agentName, type SessionInfo } from "./agentsStore";
import { projectName } from "./sessionsFilter";
import { canResume, canStop, closeSession, continueInNewSession, forgetSession, isOpen, renameSession, resumeSession, stopSession } from "./sessionActions";
import { tr } from "../lib/i18n.ts";

/** The conversation's heading when it is wide (jet-01 Agents): the title, « Agent · projet · worktree agent/<nom> », then
 * « Détacher » and « Arrêter » (« Reprendre » when the agent stopped), and « … » with the rest (« Renommer », « Clore la
 * session », « Supprimer l'historique »): every action of a session has a visible entry point (preflight M10). */
export function SessionHeader({ s, onDetach }: { s: SessionInfo; onDetach: () => void }) {
  const dialogs = useDialogs();
  const fail = useFail();
  const where = s.copy.kind.type === "worktree" ? `worktree ${s.copy.kind.branch ?? ""}`.trim() : tr("sessionHeader.session_copy");
  const items: MenuEntry[] = [
    { type: "item", icon: Pencil, key: "rename", label: tr("sessionHeader.rename"), onSelect: () => void renameSession(dialogs, fail, s) },
    { type: "item", icon: GitFork, key: "continue", label: tr("sessionHeader.new_session_with_this_context"), onSelect: () => void continueInNewSession(dialogs, fail, s, () => {}) },
    isOpen(s)
      ? { type: "item", icon: X, key: "close", label: tr("sessionHeader.close_session"), danger: true, onSelect: () => void closeSession(dialogs, fail, s) }
      : { type: "item", icon: Eraser, key: "forget", label: tr("sessionHeader.delete_history"), danger: true, onSelect: () => void forgetSession(dialogs, fail, s) },
  ];
  return (
    <div className="flex shrink-0 items-center gap-3 border-b border-border px-4 py-2.5">
      <div className="min-w-0 flex-1">
        <h2 className="truncate text-[16px] font-semibold">{s.title === "Nouvelle session" ? agentName(s.agent) : s.title}</h2>
        <p className="truncate text-[12.5px] text-text-muted">{agentName(s.agent)} · {projectName(s.project)} · {where}</p>
      </div>
      <Button size="sm" variant="secondary" onClick={onDetach}><SquareArrowOutUpRight size={14} strokeWidth={1.75} />{tr("sessionHeader.detach")}</Button>
      {canResume(s)
        ? <Button size="sm" variant="secondary" onClick={() => void resumeSession(fail, s)}><Play size={14} strokeWidth={1.75} />{tr("sessionHeader.resume")}</Button>
        : <Button size="sm" variant="secondary" disabled={!canStop(s)} onClick={() => void stopSession(fail, s)}><Square size={14} strokeWidth={1.75} className="text-danger" />{tr("sessionHeader.stop")}</Button>}
      <DropdownMenu
        items={items}
        align="end"
        trigger={(open) => (
          <Tooltip label={tr("sessionHeader.more_actions")}>
            <IconButton aria-label={tr("sessionHeader.more_actions")} size="sm" variant="ghost" onClick={open}><MoreHorizontal size={16} strokeWidth={1.75} /></IconButton>
          </Tooltip>
        )}
      />
    </div>
  );
}
