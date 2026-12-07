import { open } from "@tauri-apps/plugin-dialog";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { tr } from "../lib/i18n.ts";

/** Asks for a folder, then where to open it when this window already has a project. */
export async function chooseAndOpenProject(windowLabel: string, hasProject: boolean, dialogs: DialogsValue, path?: string) {
  const folder = path ?? (await open({ directory: true, multiple: false }));
  if (!folder) return;
  let target: "thisWindow" | "newWindow" = "thisWindow";
  if (hasProject) {
    const answer = await dialogs.confirm({
      title: tr("openProject.where_to_open_this_project"),
      body: tr("openProject.in_this_window_closes_the"),
      confirmLabel: tr("openProject.new_window"),
      altLabel: tr("openProject.in_this_window"),
      destructive: false,
    });
    if (answer === false) return;
    target = answer === "alt" ? "thisWindow" : "newWindow";
  }
  if (target === "thisWindow" && hasProject) {
    // Closing the current project may need its own confirmation (unsaved files, running processes).
    const info = await core.windowInfo(windowLabel);
    if (info.workspace) {
      const check = await core.closeWorkspace(info.workspace.id, false);
      if ((check.dirty.length || check.running.length) && !(await confirmLoss(dialogs, check.dirty, check.running))) return;
    }
  }
  try {
    await core.openProject(folder, windowLabel, target);
  } catch (e) {
    await dialogs.confirm({ title: tr("openProject.cannot_open_the_project"), body: String(e), confirmLabel: tr("openProject.close"), destructive: false });
  }
}

/** « Fermer le projet »: asks first when it would lose work (unsaved files, running processes). */
export async function closeProjectAsking(windowLabel: string, dialogs: DialogsValue) {
  const check = await core.closeProject(windowLabel, false);
  if ((check.dirty.length || check.running.length) && (await confirmLoss(dialogs, check.dirty, check.running))) await core.closeProject(windowLabel, true);
}

export async function confirmLoss(dialogs: DialogsValue, dirty: string[], running: string[], title = tr("openProject.close_the_project_anyway")): Promise<boolean> {
  const lines = [
    ...dirty.map((d) => tr("openProject.not_saved", { d })),
    ...running.map((r) => tr("openProject.running_processes", { r })),
  ];
  const ok = await dialogs.confirm({ title, body: lines.join("\n"), confirmLabel: tr("openProject.close_without_saving") });
  return ok === true;
}
