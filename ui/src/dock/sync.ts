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
  api.addPanel({
    id: panel.id,
    component: panel.kind.type,
    title: panel.title,
    params: { info: panel },
    ...(group && drop
      ? { position: { referenceGroup: group.id, direction: direction[drop.position] } }
      : drop && drop.position !== "center"
        ? { position: { direction: direction[drop.position] } } // relative to the whole window
        : {}),
    ...(panel.kind.type === "files" ? { initialWidth: 260 } : {}),
  });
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
      if (e.type === "panelAdded") place(api, e.panel, e.drop);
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
    if (api.panels.length === 0) {
      // No saved arrangement: project tree on the left, everything else on its right.
      const files = panels.filter((p) => p.kind.type === "files");
      const others = panels.filter((p) => p.kind.type !== "files");
      files.forEach((p) => place(api, p, null));
      others.forEach((p, i) => place(api, p, i === 0 && files.length ? { groupId: null, position: "right" } : null));
    } else {
      panels.forEach((p) => place(api, p, null));
    }

    const removed = api.onDidRemovePanel((p) => {
      if (movedAway.delete(p.id)) return;
      void core.closePanel(windowLabel, p.id);
    });
    const changed = api.onDidLayoutChange(() => {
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
