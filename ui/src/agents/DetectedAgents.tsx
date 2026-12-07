import { useEffect, useState } from "react";
import { Check, CircleAlert, CircleHelp, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { agentName } from "./agentsStore";
import { useWorkbench } from "../workbench/context";
import { askSettingsTab } from "../settings/SettingsPanel";
import { tr } from "../lib/i18n.ts";

type Detection =
  | { state: "missing" } | { state: "installed"; version: string | null } | { state: "needsAuth"; version: string | null } | { state: "broken"; message: string };
type Detected = [id: string, detection: Detection, latest: string | null];

const LABEL = (d: Detection) =>
  d.state === "installed" ? [tr("detectedAgents.installed"), Check, "text-accent"] as const
  : d.state === "needsAuth" ? [tr("detectedAgents.not_signed_in"), CircleHelp, "text-accent-2"] as const
  : d.state === "broken" ? [tr("detectedAgents.broken"), CircleAlert, "text-danger"] as const
  : ["absent", X, "text-text-muted"] as const;

/** « AGENTS DÉTECTÉS » (jet-01 Agents): what the machine has, one line each. Detection only: « Installer », « Mettre à
 * jour » and « Se connecter » are in Réglages › Agents (« Gérer »). */
export function DetectedAgents() {
  const { showPanel } = useWorkbench();
  const [list, setList] = useState<Detected[] | null>(null);
  useEffect(() => {
    let alive = true;
    void invoke<Detected[]>("agents_detect").then((l) => alive && setList(l), () => alive && setList([]));
    return () => { alive = false; };
  }, []);
  return (
    <div className="shrink-0 border-t border-border px-3.5 py-3">
      <div className="flex items-center pb-1.5">
        <h3 className="flex-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("detectedAgents.detected_agents")}</h3>
        <button type="button" onClick={() => { showPanel("settings"); askSettingsTab("agents"); }} className="text-[12px] text-accent hover:underline">{tr("detectedAgents.manage")}</button>
      </div>
      {list === null && <p className="text-[12px] text-text-muted">{tr("detectedAgents.searching")}</p>}
      {list?.map(([id, d]) => {
        const [text, Icon, tone] = LABEL(d);
        return (
          <div key={id} className="flex h-7 items-center gap-2 text-[13px]" title={d.state === "broken" ? d.message : undefined}>
            <Icon size={15} strokeWidth={1.75} className={`shrink-0 ${tone}`} />
            <span className="min-w-0 flex-1 truncate">{agentName(id)}</span>
            <span className="shrink-0 text-[12px] text-text-muted">{d.state === "installed" && d.version ? `${text} · ${d.version}` : text}</span>
          </div>
        );
      })}
    </div>
  );
}
