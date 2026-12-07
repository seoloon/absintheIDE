import { useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { Tabs } from "@coresys/cscl-ui";
import { KeybindingsPanel } from "./KeybindingsPanel";
import { ModulesPanel } from "./ModulesPanel";
import { SecurityPanel } from "./SecurityPanel";
import { SettingsForm } from "./SettingsForm";
import { UpdatesPanel } from "./UpdatesPanel";
import { PluginsPanel } from "./PluginsPanel";
import { AgentsSettings } from "./AgentsSettings";
import { McpSettings } from "./McpSettings";
import { useWorkbench } from "../workbench/context";
import { tr } from "../lib/i18n.ts";

export type SettingsTab = "general" | "keys" | "modules" | "agents" | "mcp" | "security" | "updates" | "plugins";
type Tab = SettingsTab;

// The tab a command asked for (« Réglages › Raccourcis », « Réglages › Sécurité »): taken when the panel mounts, or at
// once by the panel already open.
let asked: Tab | null = null;
const listeners = new Set<(t: Tab) => void>();
export function askSettingsTab(t: Tab) {
  asked = t;
  for (const l of listeners) l(t);
}

/** The tabs of « Réglages », in a project window (all of them) or on the home (`workspaceId` null: no « Agents », which
 * start in a project's terminal, and only the user's MCP servers). */
export function SettingsTabs({ tab, onTab, windowLabel, workspaceId }: { tab: Tab; onTab: (t: Tab) => void; windowLabel: string; workspaceId: number | null }) {
  const all: Array<{ id: Tab; label: string }> = [{ id: "general", label: tr("settingsPanel.general") }, { id: "keys", label: tr("settingsPanel.shortcuts") }, { id: "modules", label: "Modules" }, { id: "plugins", label: "Plugins" }, { id: "agents", label: "Agents" }, { id: "mcp", label: "MCP" }, { id: "security", label: tr("settingsPanel.security") }, { id: "updates", label: tr("settingsPanel.updates") }];
  const tabs = workspaceId === null ? all.filter((t) => t.id !== "agents") : all;
  const shown = tabs.some((t) => t.id === tab) ? tab : "general";
  return (
    <>
      <Tabs<Tab> ariaLabel={tr("settingsPanel.settings")} value={shown} onChange={onTab} className="mb-5" tabs={tabs} />
      {shown === "general" ? <SettingsForm /> : shown === "keys" ? <KeybindingsPanel /> : shown === "plugins" ? <PluginsPanel /> : shown === "modules" ? <ModulesPanel windowLabel={windowLabel} /> : shown === "agents" ? <AgentsSettings /> : shown === "mcp" ? <McpSettings workspaceId={workspaceId} /> : shown === "updates" ? <UpdatesPanel /> : <SecurityPanel />}
    </>
  );
}

/** « Réglages » as a dock panel (movable, detachable like any panel): « Général », « Raccourcis » (the keyboard
 * shortcuts, customizable), « Modules » (the language servers shipped with the IDE) and « Sécurité » (the trusted
 * folders). */
export function SettingsPanel(_: IDockviewPanelProps) {
  const { windowLabel, workspace } = useWorkbench();
  const [tab, setTab] = useState<Tab>(() => asked ?? "general");
  useEffect(() => {
    asked = null;
    const take = (t: Tab) => { asked = null; setTab(t); };
    listeners.add(take);
    return () => void listeners.delete(take);
  }, []);
  return (
    <div className="@container h-full overflow-auto bg-surface">
      <div className="mx-auto max-w-2xl px-4 py-6 @min-[560px]:px-8">
        <h1 className="pb-3 text-lg font-semibold">{tr("settingsPanel.settings")}</h1>
        <SettingsTabs tab={tab} onTab={setTab} windowLabel={windowLabel} workspaceId={workspace.id} />
      </div>
    </div>
  );
}
