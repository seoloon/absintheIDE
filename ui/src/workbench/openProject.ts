import { open } from "@tauri-apps/plugin-dialog";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";

/** Asks for a folder, then where to open it when this window already has a project. */
export async function chooseAndOpenProject(windowLabel: string, hasProject: boolean, dialogs: DialogsValue, path?: string) {
  const folder = path ?? (await open({ directory: true, multiple: false }));
  if (!folder) return;
  let target: "thisWindow" | "newWindow" = "thisWindow";
  if (hasProject) {
    const answer = await dialogs.confirm({
      title: "Où ouvrir ce projet ?",
      body: "« Dans cette fenêtre » ferme le projet actuel (et ses autres fenêtres).",
      confirmLabel: "Nouvelle fenêtre",
      altLabel: "Dans cette fenêtre",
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
    await dialogs.confirm({ title: "Impossible d'ouvrir le projet", body: String(e), confirmLabel: "Fermer", destructive: false });
  }
}

/** « Fermer le projet »: asks first when it would lose work (unsaved files, running processes). */
export async function closeProjectAsking(windowLabel: string, dialogs: DialogsValue) {
  const check = await core.closeProject(windowLabel, false);
  if ((check.dirty.length || check.running.length) && (await confirmLoss(dialogs, check.dirty, check.running))) await core.closeProject(windowLabel, true);
}

export async function confirmLoss(dialogs: DialogsValue, dirty: string[], running: string[], title = "Fermer le projet quand même ?"): Promise<boolean> {
  const lines = [
    ...dirty.map((d) => `Non enregistré : ${d}`),
    ...running.map((r) => `Processus en cours : ${r}`),
  ];
  const ok = await dialogs.confirm({ title, body: lines.join("\n"), confirmLabel: "Fermer sans enregistrer" });
  return ok === true;
}
