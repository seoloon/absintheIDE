import type { IDockviewPanelProps } from "dockview-react";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Plug, X } from "lucide-react";
import { askSettingsTab } from "../settings/SettingsPanel";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { PanelHeading } from "../dock/PanelHeading";
import { Segmented } from "../lib/Segmented";
import { useWorkbench } from "../workbench/context";
import { conversationOf, openSessions, useAgents, useSelectedSession } from "./agentsStore";
import { RulesEditor } from "./RulesEditor";
import { tr } from "../lib/i18n.ts";

/** French labels of the modes agents announce; others keep the agent's name. `bypassPermissions` is never offered: it
 * skips the permission requests, so the IDE's rules would not be asked (preflight F31). */
const MODE_LABEL: Record<string, string> = { default: tr("sessionSettingsPanel.ask"), acceptEdits: tr("sessionSettingsPanel.edits"), plan: tr("sessionSettingsPanel.plan_only"), auto: "Auto" };
const HIDDEN_MODES = ["bypassPermissions"];

/** « RÉGLAGES DE LA SESSION » (jet-01 Agents, right column), for the session the conversation shows: the permission
 * mode (the modes the agent announces), what the session may touch, and the rules. the MCP servers
 * a session gets (managed in Réglages › MCP). */
export function SessionSettingsPanel(props: IDockviewPanelProps) {
  const { workspace, showPanel } = useWorkbench();
  const state = useAgents();
  // The servers a session gets (the user's, and the project's once confirmed): edited in Réglages › MCP.
  const [servers, setServers] = useState<string[]>([]);
  useEffect(() => {
    let alive = true;
    void Promise.all([invoke<{ servers: { name: string }[] }>("mcp_list", { workspace: null }), invoke<{ servers: { name: string }[]; unconfirmed: boolean }>("mcp_list", { workspace: workspace.id })])
      .then(([mine, project]) => alive && setServers([...new Set([...mine.servers, ...(project.unconfirmed ? [] : project.servers)].map((x) => x.name))]), () => {});
    return () => { alive = false; };
  }, [workspace.id]);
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
      <PanelHeading panel={props} className="flex h-12 shrink-0 items-center pl-4 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("sessionSettingsPanel.session_settings")}</PanelHeading>
      <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-auto px-4 pb-4">
        {s && modes.length > 0 && (
          <section>
            <h3 className={h}>{tr("sessionSettingsPanel.permission_mode")}</h3>
            <Segmented<string>
              ariaLabel={tr("sessionSettingsPanel.permission_mode")}
              value={mode ?? modes[0].id}
              onChange={(m) => void core.sessionSetMode(s.id, m).catch(fail)}
              options={modes.map((m) => ({ value: m.id, label: MODE_LABEL[m.id] ?? m.name }))}
            />
          </section>
        )}
        {s && (
          <section>
            <h3 className={h}>{tr("sessionSettingsPanel.project_access")}</h3>
            <ul className="flex flex-col gap-1.5">
              {fact(true, tr("sessionSettingsPanel.read_the_whole_repository_in"))}
              {fact(true, s.copy.kind.type === "worktree" ? tr("sessionSettingsPanel.write_the_session_s_copy") : tr("sessionSettingsPanel.write_the_session_copy"))}
              {fact(false, tr("sessionSettingsPanel.env_files_and_files_ignored"))}
            </ul>
          </section>
        )}
        <section>
          <h3 className={h}>{tr("sessionSettingsPanel.rules")}</h3>
          <RulesEditor workspace={workspace.id} />
        </section>
        <section>
          <h3 className={h}>{tr("sessionSettingsPanel.mcp_servers")}</h3>
          <ul className="flex flex-col gap-1.5">
            {servers.map((n) => <li key={n} className="flex items-center gap-2 text-[13px]"><Plug size={15} strokeWidth={1.75} className="shrink-0 text-text-muted" />{n}</li>)}
          </ul>
          {servers.length === 0 && <p className="text-[12.5px] text-text-muted">{tr("sessionSettingsPanel.no_server")}</p>}
          <button type="button" onClick={() => { showPanel("settings"); askSettingsTab("mcp"); }} className="mt-2 text-[12.5px] text-accent hover:underline">{tr("sessionSettingsPanel.manage_servers")}</button>
        </section>
        {!s && <p className="text-[12.5px] text-text-muted">{tr("sessionSettingsPanel.no_open_session_in_this")}</p>}
      </div>
    </div>
  );
}
