import type { DockviewApi, IDockviewPanel } from "dockview-react";
import { core } from "../lib/core";
import type { PanelInfo } from "../dock/types";

const infoOf = (p: { params?: unknown }) => (p.params as { info?: PanelInfo } | undefined)?.info;

export const isMarkdown = (path: string) => /\.(md|markdown)$/i.test(path);

/** Shows the rendered Markdown of `editor` to its right (or focuses the existing preview of that document). */
export async function openPreview(api: DockviewApi, windowLabel: string, editor: IDockviewPanel) {
  const kind = infoOf(editor)?.kind;
  if (kind?.type !== "editor" || !isMarkdown(kind.path)) return;
  const existing = api.panels.find((p) => {
    const k = infoOf(p)?.kind;
    return k?.type === "markdownPreview" && k.doc === kind.doc;
  });
  if (existing) return existing.api.setActive();
  const p = await core.addPanel(windowLabel, { type: "markdownPreview", doc: kind.doc, path: kind.path });
  const panel = api.getPanel(p.id);
  if (!panel) return;
  const group = api.addGroup({ referenceGroup: editor.group.id, direction: "right" });
  panel.api.moveTo({ group });
  editor.api.setActive();
}
