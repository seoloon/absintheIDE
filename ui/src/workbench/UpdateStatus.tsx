import { CircleArrowUp, LoaderCircle, TriangleAlert } from "lucide-react";
import { Tooltip } from "../lib/Tooltip";
import { askSettingsTab } from "../settings/SettingsPanel";
import { useUpdate } from "../update/updateStore";
import { useWorkbench } from "./context";
import { tr } from "../lib/i18n.ts";

const item = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-accent-2 hover:bg-surface-hover";

/** The status bar's discreet announcement (no modal): a version available, its download, or a failed installation.
 * A click opens « Réglages › Mises à jour ». */
export function UpdateStatus() {
  const u = useUpdate();
  const { runShortcut } = useWorkbench();
  if (!u) return null;
  const open = () => { runShortcut("settings"); askSettingsTab("updates"); };
  const [icon, text, tip] =
    u.kind === "available" ? [<CircleArrowUp key="i" size={14} strokeWidth={1.75} />, tr("updateStatus.update", { version: u.version }), tr("updateStatus.a_new_version_is_available")]
    : u.kind === "downloading" ? [<LoaderCircle key="i" size={14} strokeWidth={1.75} className="animate-spin" />, u.total ? tr("updateStatus.downloading", { value: Math.round((u.done / u.total) * 100) }) : tr("updateStatus.downloading_2"), tr("updateStatus.downloading_the_update")]
    : u.kind === "ready" ? [<CircleArrowUp key="i" size={14} strokeWidth={1.75} />, tr("updateStatus.restart_for", { version: u.version }), tr("updateStatus.update_ready_restart_to_install")]
    : u.kind === "installing" ? [<LoaderCircle key="i" size={14} strokeWidth={1.75} className="animate-spin" />, tr("updateStatus.installing"), tr("updateStatus.the_ide_restarts_to_install")]
    : u.kind === "incomplete" ? [<TriangleAlert key="i" size={14} strokeWidth={1.75} />, tr("updateStatus.update_not_completed", { version: u.version }), tr("updateStatus.the_last_installation_did_not")]
    : [null, "", ""];
  if (!icon) return null;
  return (
    <Tooltip label={tip as string}>
      <button type="button" className={item} onClick={open}>{icon}{text}</button>
    </Tooltip>
  );
}
