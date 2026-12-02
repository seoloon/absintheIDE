import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";

/** Closes a tab, asking first when that would lose work: the last editor of a modified document, or a
 * terminal whose shell runs a command (closing stops it). */
export async function closePanelSafely(windowLabel: string, panel: { id: string; title?: string; close: () => void }, dialogs: DialogsValue) {
  const risk = await core.panelCloseRisk(windowLabel, panel.id);
  if (risk) {
    const name = (panel.title ?? "").replace(/ ●$/, "");
    const ok = await dialogs.confirm(
      risk === "unsaved"
        ? { title: `Fermer « ${name} » sans enregistrer ?`, body: "Les modifications non enregistrées seront perdues.", confirmLabel: "Fermer sans enregistrer" }
        : { title: `Fermer le terminal « ${name} » ?`, body: "Une commande est en cours : elle sera arrêtée.", confirmLabel: "Arrêter et fermer" },
    );
    if (ok !== true) return;
  }
  panel.close();
}
