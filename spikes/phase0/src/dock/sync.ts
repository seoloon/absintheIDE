import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DockviewApi, Direction } from "dockview-react";
import type { DropTarget, PanelInfo } from "./types";

const direction: Record<DropTarget["position"], Direction> = {
  left: "left", right: "right", top: "above", bottom: "below", center: "within",
};

function place(api: DockviewApi, panel: PanelInfo, drop: DropTarget | null) {
  if (api.getPanel(panel.id)) return;
  const group = drop?.groupId ? api.getGroup(drop.groupId) : undefined;
  api.addPanel({
    id: panel.id,
    component: panel.kind.type,
    title: panel.title,
    params: { info: panel },
    ...(group && drop ? { position: { referenceGroup: group.id, direction: direction[drop.position] } } : {}),
  });
}

/** Mirrors the core registry into this window's dockview. Returns an unbind function. */
export function bindWindow(api: DockviewApi, windowLabel: string): () => void {
  // Panels removed because the core moved them elsewhere must not be closed in the core.
  const movedAway = new Set<string>();
  const disposers: Array<() => void> = [];
  let alive = true;

  const sub = api.onDidRemovePanel((p) => {
    if (movedAway.delete(p.id)) return;
    void invoke("close_panel", { id: p.id });
  });
  disposers.push(() => sub.dispose());

  void (async () => {
    const offAdded = await listen<{ panel: PanelInfo; drop: DropTarget | null }>("panel-added", (e) => place(api, e.payload.panel, e.payload.drop), { target: windowLabel });
    const offRemoved = await listen<{ id: string }>("panel-removed", (e) => {
      const p = api.getPanel(e.payload.id);
      if (!p) return;
      movedAway.add(e.payload.id);
      p.api.close();
    }, { target: windowLabel });
    disposers.push(offAdded, offRemoved);
    if (!alive) return disposers.forEach((d) => d());

    const panels = await invoke<PanelInfo[]>("list_panels", { window: windowLabel });
    panels.forEach((p) => place(api, p, null));
    if (windowLabel === "main") requestAnimationFrame(() => requestAnimationFrame(() => void invoke("mark_interactive")));
    if (windowLabel === "main" && panels.length === 0) {
      await invoke("add_panel", { window: windowLabel, kind: { type: "welcome" } });
      for (const path of await invoke<string[]>("startup_files")) {
        await invoke("add_panel", { window: windowLabel, kind: { type: "editor", path } });
      }
      if (await invoke<boolean>("startup_terminal")) {
        const termId = await invoke<number>("spawn_terminal", { cols: 80, rows: 24 });
        await invoke("add_panel", { window: windowLabel, kind: { type: "terminal", termId } });
      }
    }
  })();

  return () => { alive = false; disposers.forEach((d) => d()); };
}
