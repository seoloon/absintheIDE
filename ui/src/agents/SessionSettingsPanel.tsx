import type { IDockviewPanelProps } from "dockview-react";
import { Check, X } from "lucide-react";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { PanelHeading } from "../dock/PanelHeading";
import { Segmented } from "../lib/Segmented";
import { useWorkbench } from "../workbench/context";
import { conversationOf, openSessions, useAgents, useSelectedSession } from "./agentsStore";
import { RulesEditor } from "./RulesEditor";

/** French labels of the modes agents announce; others keep the agent's name. `bypassPermissions` is never offered: it
 * skips the permission requests, so the IDE's rules would not be asked (preflight F31). */
const MODE_LABEL: Record<string, string> = { default: "Demander", acceptEdits: "Éditions", plan: "Plan seul", auto: "Auto" };
const HIDDEN_MODES = ["bypassPermissions"];

/** « RÉGLAGES DE LA SESSION » (jet-01 Agents, right column), for the session the conversation shows: the permission
 * mode (the modes the agent announces), what the session may touch, and the rules. MCP servers come with
 * Réglages › MCP (Task 10): nothing is shown for them before they work (preflight F29). */
export function SessionSettingsPanel(props: IDockviewPanelProps) {
  const { workspace } = useWorkbench();
  const state = useAgents();
  const selected = useSelectedSession();
  const fail = useFail();
  const open = openSessions(state);
  const s = open.find((x) => x.id === selected) ?? open[open.length - 1];
  const mode = s ? conversationOf(s.id).mode ?? s.modes?.currentModeId : undefined;
  const modes = s?.modes?.availableModes.filter((m) => !HIDDEN_MODES.includes(m.id)) ?? [];
  const fact = (ok: boolean, text: string) => (
    <li className="flex items-center gap-2 text-[13px]">
      {ok ? <Check size={15} strokeWidth={1.75} className="shrink-0 text-accent" /> : <X size={15} strokeWidth={1.75} className="shrink-0 text-text-muted" />}
      <span className={ok ? "" : "text-text-muted"}>{text}</span>
    </li>
  );
  const h = "pb-2 text-[13px] text-text-muted";
  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-12 shrink-0 items-center pl-4 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Réglages de la session</PanelHeading>
      <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-auto px-4 pb-4">
        {s && modes.length > 0 && (
          <section>
            <h3 className={h}>Mode de permission</h3>
            <Segmented<string>
              ariaLabel="Mode de permission"
              value={mode ?? modes[0].id}
              onChange={(m) => void core.sessionSetMode(s.id, m).catch(fail)}
              options={modes.map((m) => ({ value: m.id, label: MODE_LABEL[m.id] ?? m.name }))}
            />
          </section>
        )}
        {s && (
          <section>
            <h3 className={h}>Accès au projet</h3>
            <ul className="flex flex-col gap-1.5">
              {fact(true, "Lecture : tout le dépôt (dans la copie)")}
              {fact(true, s.copy.kind.type === "worktree" ? "Écriture : la copie de la session" : "Écriture : la copie de session")}
              {fact(false, "Fichiers .env et ignorés par Git : hors de la copie")}
            </ul>
          </section>
        )}
        <section>
          <h3 className={h}>Règles</h3>
          <RulesEditor workspace={workspace.id} />
        </section>
        {!s && <p className="text-[12.5px] text-text-muted">Aucune session ouverte dans ce projet : le mode et l’accès apparaissent avec elle.</p>}
      </div>
    </div>
  );
}
