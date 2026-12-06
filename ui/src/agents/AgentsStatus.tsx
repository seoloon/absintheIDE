import { Sparkles } from "lucide-react";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { isActive } from "./sessionsFilter";
import { useAgents } from "./agentsStore";
import { applyPreset } from "./layoutPreset";
import { useFail } from "../lib/clipboard";

/** The status bar's agents item: sessions at work and permissions waiting, in every open project; a click opens the
 * « Agents » layout. Nothing while there is no open session. */
export function AgentsStatus() {
  const { dock, windowLabel } = useWorkbench();
  const state = useAgents();
  const fail = useFail();
  const active = state.all.filter(isActive).length;
  const waiting = state.all.reduce((n, s) => n + s.pendingPermissions.length, 0);
  if (!active && !waiting) return null;
  const text = [active ? `${active} active${active > 1 ? "s" : ""}` : "", waiting ? `${waiting} permission${waiting > 1 ? "s" : ""} en attente` : ""].filter(Boolean).join(" · ");
  return (
    <Tooltip label="Sessions d’agents : ouvrir la disposition Agents">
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
