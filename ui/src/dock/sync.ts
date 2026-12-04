import type { DockviewApi, Direction } from "dockview-react";
import { core, onCore } from "../lib/core";
import type { DropTarget, PanelInfo } from "./types";

const direction: Record<DropTarget["position"], Direction> = {
  left: "left", right: "right", top: "above", bottom: "below", center: "within",
};

export function place(api: DockviewApi, panel: PanelInfo, drop: DropTarget | null) {
  const existing = api.getPanel(panel.id);
  if (existing) {
    existing.api.updateParameters({ info: panel });
    return;
  }
  const group = drop?.groupId ? api.getGroup(drop.groupId) : undefined;
  const position = group && drop
    ? { referenceGroup: group.id, direction: direction[drop.position] }
    : drop && drop.position !== "center"
      ? { direction: direction[drop.position] } // relative to the whole window
      : defaultPosition(api, panel);
  const before = new Set(api.groups.map((g) => g.id));
  const added = api.addPanel({ id: panel.id, component: panel.kind.type, title: panel.title, params: { info: panel }, ...(position ? { position } : {}) });
  // A new group gets the design's size (jet-01): project tree 256 px wide, bottom panels 248 px high.
  if (!before.has(added.group.id)) {
    if (SIDE.includes(panel.kind.type)) added.group.api.setSize({ width: 256 });
    if (BOTTOM.includes(panel.kind.type)) added.group.api.setSize({ height: 248 });
    // « Historique »: the right column, 360 px (jet-01 Git).
    if (panel.kind.type === "history") added.group.api.setSize({ width: 360 });
  }
}

const kindOf = (p: { params?: unknown }) => (p.params as { info?: PanelInfo } | undefined)?.info?.kind.type;
/** The bottom panel's tabs (jet-01): terminals, « Problèmes », « Cargo », « Sortie », then « Console de débogage ». */
export const BOTTOM = ["terminal", "problems", "cargo", "output", "debugConsole"];
/** The side panels, shown one at a time by the activity bar. */
const SIDE = ["files", "git", "routes", "debug"];

/** Where a panel goes when nothing says otherwise: tree on the left, editors in the middle, bottom panels below the editors. */
function defaultPosition(api: DockviewApi, panel: PanelInfo) {
  const groupWith = (...types: string[]) => api.groups.find((g) => g.panels.some((p) => types.includes(kindOf(p) ?? "")));
  const same = (g: { id: string } | undefined) => (g ? { referenceGroup: g.id, direction: "within" as const } : undefined);
  const center = groupWith("editor", "diff", "welcome");
  switch (panel.kind.type) {
    case "files":
    case "git": // « Git », « Routes » and « Débogage » next to the explorer
    case "routes":
    case "debug":
      return same(groupWith(...SIDE)) ?? (api.groups.length ? { direction: "left" as const } : undefined);
    case "terminal":
    case "problems":
    case "cargo":
    case "output":
    case "debugConsole": {
      const bottom = groupWith(...BOTTOM);
      if (!bottom) return center ? { referenceGroup: center.id, direction: "below" as const } : undefined;
      // In the design's order (terminals, « Problèmes », « Cargo », « Sortie »): after the tabs that come before it.
      const rank = BOTTOM.indexOf(panel.kind.type);
      return { ...same(bottom)!, index: bottom.panels.filter((p) => BOTTOM.indexOf(kindOf(p) ?? "") <= rank).length };
    }
    case "history": // the right column of the editors (jet-01 Git)
      return center ? { referenceGroup: center.id, direction: "right" as const } : { direction: "right" as const };
    default: {
      if (center) return same(center);
      // Right of the side column (the explorer, or « Git » alone), never inside it.
      const side = groupWith(...SIDE);
      const term = groupWith(...BOTTOM);
      if (term) return { referenceGroup: term.id, direction: "above" as const };
      return side ? { referenceGroup: side.id, direction: "right" as const } : undefined;
    }
  }
}

/** No saved arrangement: tree, then editors, then bottom panels, each in its default place, at the design's sizes. */
function buildDefault(api: DockviewApi, panels: PanelInfo[]) {
  const order = [...SIDE, "welcome", "editor", "diff", "history", ...BOTTOM];
  [...panels].sort((a, b) => order.indexOf(a.kind.type) - order.indexOf(b.kind.type)).forEach((p) => place(api, p, null));
  // Sizes only stick once the neighbours exist and the dock has its real size (a freshly loaded window lays out at 0 first).
  const groupOf = (type: string) => api.groups.find((g) => g.panels.some((p) => kindOf(p) === type));
  let tries = 60;
  const apply = () => {
    if (api.width === 0 && tries-- > 0) return void requestAnimationFrame(apply);
    groupOf("files")?.api.setSize({ width: 256 });
    groupOf("history")?.api.setSize({ width: 360 });
    api.groups.find((g) => g.panels.some((p) => BOTTOM.includes(kindOf(p) ?? "")))?.api.setSize({ height: 248 });
  };
  requestAnimationFrame(apply);
}

/** Docks being rebuilt by resetLayout: their panels leave dockview but stay open in the core. */
const resetting = new WeakSet<DockviewApi>();

/** « Réinitialiser la disposition » (cahier §3.2): same panels, default arrangement. Terminals and documents keep running. */
export async function resetLayout(api: DockviewApi, windowLabel: string) {
  const panels = await core.listPanels(windowLabel);
  resetting.add(api);
  try {
    api.clear();
  } finally {
    resetting.delete(api);
  }
  buildDefault(api, panels);
}

/** Mirrors the core registry into this window's dockview and reports layout changes. */
export function bindWindow(api: DockviewApi, windowLabel: string, savedDock: unknown | null): () => void {
  // Panels removed because the core moved them elsewhere must not be closed in the core.
  const movedAway = new Set<string>();
  const disposers: Array<() => void> = [];
  let alive = true;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  void (async () => {
    const off = await onCore(windowLabel, (e) => {
      if (e.type === "panelAdded") {
        place(api, e.panel, e.drop);
        // Also reveals the window's own explorer (or other one-per-window panel) when a duplicate was sent here.
        api.getPanel(e.panel.id)?.api.setActive();
      }
      if (e.type === "panelRemoved") {
        const p = api.getPanel(e.id);
        if (!p) return;
        movedAway.add(e.id);
        p.api.close();
      }
    });
    disposers.push(off);
    if (!alive) return disposers.forEach((d) => d());

    const panels = await core.listPanels(windowLabel);
    const ids = new Set(panels.map((p) => p.id));
    const dock = savedDock as { panels?: Record<string, unknown> } | null;
    // Restore the saved arrangement only if it describes exactly the panels the core has.
    if (dock?.panels && Object.keys(dock.panels).length === ids.size && Object.keys(dock.panels).every((id) => ids.has(id))) {
      try {
        api.fromJSON(dock as Parameters<DockviewApi["fromJSON"]>[0]);
      } catch (err) {
        console.error("saved layout rejected", err);
        api.clear();
      }
    }
    if (api.panels.length === 0) buildDefault(api, panels);
    else panels.forEach((p) => place(api, p, null));

    const removed = api.onDidRemovePanel((p) => {
      if (movedAway.delete(p.id) || resetting.has(api)) return;
      void core.closePanel(windowLabel, p.id);
    });
    // Design jet-01: the explorer (and « Routes ») are side panels without a tab bar when alone in their group: the
    // activity bar switches between them.
    const headers = () => api.groups.forEach((g) => {
      const explorer = g.panels.length > 0 && g.panels.every((p) => SIDE.includes(kindOf(p) ?? ""));
      // « Historique » alone: the right column of jet-01 Git, its own header (and its close button) only.
      const history = g.panels.length > 0 && g.panels.every((p) => kindOf(p) === "history");
      g.header.hidden = explorer || history;
      // Side and bottom panels keep their size when the window resizes: low layout priority, and editors high so the
      // editor area absorbs the difference (a branch is `low` as soon as one child is, so `normal` editors would lose).
      // shortcut: dockview only takes `priority` at creation; set its internal field until it exposes a setter.
      const bottom = g.panels.length > 0 && g.panels.every((p) => BOTTOM.includes(kindOf(p) ?? ""));
      (g as unknown as { _priority?: string })._priority = explorer || bottom || history ? "low" : "high";
      // Minimum sizes keep every group usable when the window shrinks (only set on change: it relayouts).
      const minW = explorer ? 160 : 200;
      if (g.minimumWidth !== minW || g.minimumHeight !== 100) g.api.setConstraints({ minimumWidth: minW, minimumHeight: 100 });
    });
    headers();
    const changed = api.onDidLayoutChange(() => {
      headers();
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => void core.saveWindowDock(windowLabel, api.toJSON()), 500);
    });
    disposers.push(() => removed.dispose(), () => changed.dispose());
  })();

  return () => {
    alive = false;
    clearTimeout(saveTimer);
    disposers.forEach((d) => d());
  };
}
