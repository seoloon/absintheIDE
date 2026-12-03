import { useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { Tabs } from "@coresys/cscl-ui";
import { ModulesPanel } from "./ModulesPanel";
import { SettingsForm } from "./SettingsForm";

type Tab = "general" | "modules";

/** « Réglages » as a dock panel (movable, detachable like any panel): « Général », and « Modules » (the language
 * servers shipped with the IDE). */
export function SettingsPanel(_: IDockviewPanelProps) {
  const [tab, setTab] = useState<Tab>("general");
  return (
    <div className="h-full overflow-auto bg-surface">
      <div className="mx-auto max-w-2xl px-8 py-6">
        <h1 className="pb-3 text-lg font-semibold">Réglages</h1>
        <Tabs<Tab> ariaLabel="Réglages" value={tab} onChange={setTab} className="mb-5" tabs={[{ id: "general", label: "Général" }, { id: "modules", label: "Modules" }]} />
        {tab === "general" ? <SettingsForm /> : <ModulesPanel />}
      </div>
    </div>
  );
}
