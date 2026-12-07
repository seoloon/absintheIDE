import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { tr } from "../lib/i18n.ts";

/** Closes a tab, asking first when that would lose work: the last editor of a modified document, or a
 * terminal whose shell runs a command (closing stops it). */
export async function closePanelSafely(windowLabel: string, panel: { id: string; title?: string; close: () => void }, dialogs: DialogsValue) {
  const risk = await core.panelCloseRisk(windowLabel, panel.id);
  if (risk) {
    const name = (panel.title ?? "").replace(/ ●$/, "");
    const ok = await dialogs.confirm(
      risk === "unsaved"
        ? { title: tr("closePanel.close_without_saving", { name }), body: tr("closePanel.unsaved_changes_will_be_lost"), confirmLabel: tr("closePanel.close_without_saving_2") }
        : { title: tr("closePanel.close_terminal", { name }), body: tr("closePanel.a_command_is_running_it"), confirmLabel: tr("closePanel.stop_and_close") },
    );
    if (ok !== true) return;
  }
  panel.close();
}
