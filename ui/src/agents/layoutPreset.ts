// « Disposition » of the title bar (preflight F28): « Code » (the editors; the sessions and settings columns closed) and
// « Agents » (jet-01 Agents: sessions | conversation | session settings). Applied to this window through the core's
// panels and dockview's sizes; nothing else is managed (the user arranges panels freely).
import type { DockviewApi } from "dockview-react";
import { core } from "../lib/core";
import { SIDE } from "../dock/groups";

export type Preset = "code" | "agents";
const kindOf = (p: { params?: unknown }) => (p.params as { info?: { kind: { type: string } } } | undefined)?.info?.kind.type;
const COLUMNS = ["agentSessions", "agentSettings"];

/** The layout the window is in: « Agents » while the sessions column is open. */
export const presetOf = (dock: DockviewApi): Preset => (dock.panels.some((p) => kindOf(p) === "agentSessions") ? "agents" : "code");

export async function applyPreset(dock: DockviewApi, windowLabel: string, preset: Preset): Promise<void> {
  if (preset === "code") {
    for (const p of dock.panels.filter((p) => COLUMNS.includes(kindOf(p) ?? ""))) await core.closePanel(windowLabel, p.id);
    return;
  }
  // The project's side panels (explorer, Git…) make room: the activity bar brings them back. Open documents stay open.
  for (const p of dock.panels.filter((p) => SIDE.includes(kindOf(p) ?? ""))) p.api.close();
  for (const type of ["agentSessions", "agentSettings", "agentConversation"] as const) {
    if (!dock.panels.some((p) => kindOf(p) === type)) await core.addPanel(windowLabel, { type });
  }
  // Sizes stick once the new groups are laid out.
  await new Promise((r) => setTimeout(r, 400));
  const group = (type: string) => dock.panels.find((p) => kindOf(p) === type)?.group;
  // `setSize` gives a little less than asked (the gaps between groups): asked again, corrected (as the dock's restore does).
  const fit = (type: string, want: number) => {
    const g = group(type);
    if (!g) return;
    g.api.setSize({ width: want });
    if (Math.abs(g.api.width - want) >= 0.5) g.api.setSize({ width: 2 * want - g.api.width });
  };
  fit("agentSessions", 300);
  fit("agentSettings", 300);
  // The conversation takes what the columns leave, the editors keeping a strip.
  fit("agentConversation", Math.max(480, dock.width - 2 * 300 - 200));
}
