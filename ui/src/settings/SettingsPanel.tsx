import { useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { Tabs } from "@coresys/cscl-ui";
import { KeybindingsPanel } from "./KeybindingsPanel";
import { ModulesPanel } from "./ModulesPanel";
import { SecurityPanel } from "./SecurityPanel";
import { SettingsForm } from "./SettingsForm";
import { UpdatesPanel } from "./UpdatesPanel";
import { AgentsSettings } from "./AgentsSettings";
import { McpSettings } from "./McpSettings";

export type SettingsTab = "general" | "keys" | "modules" | "agents" | "mcp" | "security" | "updates";
type Tab = SettingsTab;

// The tab a command asked for (« Réglages › Raccourcis », « Réglages › Sécurité »): taken when the panel mounts, or at
// once by the panel already open.
let asked: Tab | null = null;
const listeners = new Set<(t: Tab) => void>();
export function askSettingsTab(t: Tab) {
  asked = t;
  for (const l of listeners) l(t);
}

/** « Réglages » as a dock panel (movable, detachable like any panel): « Général », « Raccourcis » (the keyboard
 * shortcuts, customizable), « Modules » (the language servers shipped with the IDE) and « Sécurité » (the trusted
 * folders). */
export function SettingsPanel(_: IDockviewPanelProps) {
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
        <h1 className="pb-3 text-lg font-semibold">Réglages</h1>
        <Tabs<Tab> ariaLabel="Réglages" value={tab} onChange={setTab} className="mb-5" tabs={[{ id: "general", label: "Général" }, { id: "keys", label: "Raccourcis" }, { id: "modules", label: "Modules" }, { id: "agents", label: "Agents" }, { id: "mcp", label: "MCP" }, { id: "security", label: "Sécurité" }, { id: "updates", label: "Mises à jour" }]} />
        {tab === "general" ? <SettingsForm /> : tab === "keys" ? <KeybindingsPanel /> : tab === "modules" ? <ModulesPanel /> : tab === "agents" ? <AgentsSettings /> : tab === "mcp" ? <McpSettings /> : tab === "updates" ? <UpdatesPanel /> : <SecurityPanel />}
      </div>
    </div>
  );
}
