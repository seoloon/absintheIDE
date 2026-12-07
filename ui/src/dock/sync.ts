import type { DockviewApi, Direction } from "dockview-react";
import { core, onCore } from "../lib/core";
import { closeIfGone } from "./removal";
import { BOTTOM, groupLook, placeOf, reopenAt, RIGHT, SIDE, type Rect } from "./groups";
import type { DropTarget, PanelInfo } from "./types";

const direction: Record<DropTarget["position"], Direction> = {
  left: "left", right: "right", top: "above", bottom: "below", center: "within",
};

export function place(api: DockviewApi, panel: PanelInfo, drop: DropTarget | null) {
  const existing = api.getPanel(panel.id);
  if (existing) {
    existing.api.updateParameters({ info: panel });
    existing.api.setTitle(panel.title); // a language change renames panels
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
    // « Historique », « Agents »: the right column, 360 px (jet-01 Git, Main).
    if (RIGHT.includes(panel.kind.type)) added.group.api.setSize({ width: 360 });
  }
}

const kindOf = (p: { params?: unknown }) => (p.params as { info?: PanelInfo } | undefined)?.info?.kind.type;

/** Where each side panel (and « Historique ») of this window last was (`placeOf`), kept while it is closed: the
 * activity bar closes it and reopens it there. One module per window (webview): one map per window. */
const lastPlace = new Map<string, DropTarget>();

/** Records where the window's side panels are now (on every layout change). */
function rememberPlaces(api: DockviewApi) {
  const rects = api.groups.map((g) => {
    const b = g.element.getBoundingClientRect();
    return { id: g.id, rect: { x: b.x, y: b.y, w: b.width, h: b.height } as Rect };
  });
  const x = Math.min(...rects.map((r) => r.rect.x)), y = Math.min(...rects.map((r) => r.rect.y));
  const dock = { x, y, w: Math.max(...rects.map((r) => r.rect.x + r.rect.w)) - x, h: Math.max(...rects.map((r) => r.rect.y + r.rect.h)) - y };
  if (!(dock.w > 0 && dock.h > 0)) return; // not laid out yet (or no group)
  api.groups.forEach((g, i) => {
    const kinds = g.panels.map(kindOf).filter((k) => k && (SIDE.includes(k) || RIGHT.includes(k)));
    if (!kinds.length) return;
    const at = placeOf({ ...rects[i], panels: g.panels.length }, dock, rects.filter((_, j) => j !== i));
    if (at) kinds.forEach((k) => lastPlace.set(k!, at));
  });
}

/** Where a panel goes when nothing says otherwise: tree on the left, editors in the middle, bottom panels below the editors. */
function defaultPosition(api: DockviewApi, panel: PanelInfo) {
  const groupWith = (...types: string[]) => api.groups.find((g) => g.panels.some((p) => types.includes(kindOf(p) ?? "")));
  const same = (g: { id: string } | undefined) => (g ? { referenceGroup: g.id, direction: "within" as const } : undefined);
  const center = groupWith("editor", "diff", "welcome");
  // A side panel (or « Historique ») goes back where it last was; a side panel never placed goes to the side-only
  // column (« Git », « Rechercher », « Routes » and « Débogage » next to the explorer), else the window's left.
  const at = reopenAt(panel.kind.type, lastPlace.get(panel.kind.type), api.groups.map((g) => ({ id: g.id, kinds: g.panels.map(kindOf) })));
  if (at && !api.groups.length) return undefined;
  if (at) return at.groupId ? { referenceGroup: at.groupId, direction: direction[at.position] } : { direction: direction[at.position] };
  switch (panel.kind.type) {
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
    case "agentSessions": // the « Agents » layout: sessions at the window's left, settings at its right
      return { direction: "left" as const };
    case "agentSettings":
      return { direction: "right" as const };
    case "history": // the right column of the editors (jet-01 Git, Main)
    case "docker": // jet-01 Data: Docker is the right column
    case "agentConversation":
      return center ? { referenceGroup: center.id, direction: "right" as const } : { direction: "right" as const };
    default: {
      if (center) return same(center);
      // Right of the side column (the explorer, or « Git » alone), never inside it.
      const side = api.groups.find((g) => {
        const look = groupLook(g.panels.map(kindOf));
        return look.side && !look.historyOnly;
      });
      const term = groupWith(...BOTTOM);
      if (term) return { referenceGroup: term.id, direction: "above" as const };
      return side ? { referenceGroup: side.id, direction: "right" as const } : undefined;
    }
  }
}

/** No saved arrangement: tree, then editors, then bottom panels, each in its default place, at the design's sizes. */
function buildDefault(api: DockviewApi, panels: PanelInfo[]) {
  const order = [...SIDE, "welcome", "editor", "diff", ...RIGHT, ...BOTTOM];
  [...panels].sort((a, b) => order.indexOf(a.kind.type) - order.indexOf(b.kind.type)).forEach((p) => place(api, p, null));
  // Sizes only stick once the neighbours exist and the dock has its real size (a freshly loaded window lays out at 0 first).
  const groupOf = (type: string) => api.groups.find((g) => g.panels.some((p) => kindOf(p) === type));
  let tries = 60;
  const apply = () => {
    if (api.width === 0 && tries-- > 0) return void requestAnimationFrame(apply);
    groupOf("files")?.api.setSize({ width: 256 });
    for (const t of RIGHT) groupOf(t)?.api.setSize({ width: 360 });
    api.groups.find((g) => g.panels.some((p) => BOTTOM.includes(kindOf(p) ?? "")))?.api.setSize({ height: 248 });
  };
  requestAnimationFrame(apply);
}

/** « Réinitialiser la disposition » (cahier §3.2): same panels, default arrangement. Terminals and documents keep running. */
export async function resetLayout(api: DockviewApi, windowLabel: string) {
  const panels = await core.listPanels(windowLabel);
  // The same panels come back in this task: they stay open in the core (`closeIfGone`).
  lastPlace.clear(); // the default places, not the ones the user had
  api.clear();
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
      if (movedAway.delete(p.id)) return;
      closeIfGone(p.id, (id) => !!api.getPanel(id), (id) => void core.closePanel(windowLabel, id));
    });
    // Design jet-01: the side column (explorer, « Git », « Routes »…, switched by the activity bar) and « Historique »
    // alone show no tab bar; their heading drags them (`PanelHeading`). Among editors they are tabs. Recomputed on
    // every layout change, so a saved layout's own `hideHeader` never sticks.
    const headers = () => api.groups.forEach((g) => {
      const kinds = g.panels.map(kindOf);
      const { side, bottom, historyOnly } = groupLook(kinds);
      g.header.hidden = side;
      // Side and bottom panels keep their size when the window resizes: low layout priority, and editors high so the
      // editor area absorbs the difference (a branch is `low` as soon as one child is, so `normal` editors would lose).
      // shortcut: dockview only takes `priority` at creation; set its internal field until it exposes a setter.
      (g as unknown as { _priority?: string })._priority = side || bottom ? "low" : "high";
      // Minimum sizes keep every group usable when the window shrinks (only set on change: it relayouts).
      const minW = side && !historyOnly ? 160 : 200;
      if (g.minimumWidth !== minW || g.minimumHeight !== 100) g.api.setConstraints({ minimumWidth: minW, minimumHeight: 100 });
    });
    headers();
    rememberPlaces(api);
    // A group added or closed: dockview shares the room equally among the others (`Sizing.Distribute`), so the side
    // column grew each time « Historique » closed (jet-01 Git: 299 px became 396). The side, bottom and « Historique »
    // groups get their size back; the editors take the difference. A resize by the user is kept.
    let kept = new Map<string, [number, number]>();
    let restoring = false;
    const keep = () => { kept = new Map(api.groups.map((g) => [g.id, [g.api.width, g.api.height]])); };
    const sameGroups = () => api.groups.length === kept.size && api.groups.every((g) => kept.has(g.id));
    const restore = () => {
      restoring = true;
      for (const g of api.groups) {
        const size = kept.get(g.id);
        if (!size) continue;
        const { side, bottom } = groupLook(g.panels.map(kindOf));
        // `setSize` gives a little less than asked (the gaps between groups): asked again, corrected.
        const fit = (now: () => number, set: (v: number) => void, want: number) => {
          if (want <= 0 || Math.abs(now() - want) < 0.5) return;
          set(want);
          if (Math.abs(now() - want) >= 0.5) set(2 * want - now());
        };
        if (side) fit(() => g.api.width, (width) => g.api.setSize({ width }), size[0]);
        if (bottom) fit(() => g.api.height, (height) => g.api.setSize({ height }), size[1]);
      }
      restoring = false;
    };
    keep();
    const changed = api.onDidLayoutChange(() => {
      if (!restoring) {
        if (!sameGroups()) restore();
        keep();
      }
      headers();
      rememberPlaces(api);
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
