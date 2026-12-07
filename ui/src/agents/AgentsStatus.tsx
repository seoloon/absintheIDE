import { Sparkles } from "lucide-react";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { isActive } from "./sessionsFilter";
import { useAgents } from "./agentsStore";
import { applyPreset } from "./layoutPreset";
import { useFail } from "../lib/clipboard";
import { tr, trn } from "../lib/i18n.ts";

/** The status bar's agents item: sessions at work and permissions waiting, in every open project; a click opens the
 * « Agents » layout. Nothing while there is no open session. */
export function AgentsStatus() {
  const { dock, windowLabel } = useWorkbench();
  const state = useAgents();
  const fail = useFail();
  const active = state.all.filter(isActive).length;
  const waiting = state.all.reduce((n, s) => n + s.pendingPermissions.length, 0);
  if (!active && !waiting) return null;
  const text = [active ? trn("count.active", active) : "", waiting ? trn("count.permission_waiting", waiting) : ""].filter(Boolean).join(" · ");
  return (
    <Tooltip label={tr("agentsStatus.agent_sessions_open_the_agents")}>
      <button
        type="button"
        onClick={() => dock && void applyPreset(dock, windowLabel, "agents").catch(fail)}
        className={`flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] hover:bg-surface-hover ${waiting ? "text-accent-2" : "text-text-muted"}`}
      >
        <Sparkles size={14} strokeWidth={1.75} />{text}
      </button>
    </Tooltip>
  );
}
