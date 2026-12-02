import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";

/** Closes a tab, asking first when it is the last editor of a modified document (no silent data loss). */
export async function closePanelSafely(windowLabel: string, panel: { id: string; title?: string; close: () => void }, dialogs: DialogsValue) {
  if (await core.panelCloseRisk(windowLabel, panel.id)) {
    const name = (panel.title ?? "").replace(/ ●$/, "");
    const ok = await dialogs.confirm({ title: `Fermer « ${name} » sans enregistrer ?`, body: "Les modifications non enregistrées seront perdues.", confirmLabel: "Fermer sans enregistrer" });
    if (ok !== true) return;
  }
  panel.close();
}
