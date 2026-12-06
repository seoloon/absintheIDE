import { CircleArrowUp, LoaderCircle, TriangleAlert } from "lucide-react";
import { Tooltip } from "../lib/Tooltip";
import { askSettingsTab } from "../settings/SettingsPanel";
import { useUpdate } from "../update/updateStore";
import { useWorkbench } from "./context";

const item = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-accent-2 hover:bg-surface-hover";

/** The status bar's discreet announcement (no modal): a version available, its download, or a failed installation.
 * A click opens « Réglages › Mises à jour ». */
export function UpdateStatus() {
  const u = useUpdate();
  const { runShortcut } = useWorkbench();
  if (!u) return null;
  const open = () => { runShortcut("settings"); askSettingsTab("updates"); };
  const [icon, text, tip] =
    u.kind === "available" ? [<CircleArrowUp key="i" size={14} strokeWidth={1.75} />, `Mise à jour ${u.version}`, "Une nouvelle version est disponible"]
    : u.kind === "downloading" ? [<LoaderCircle key="i" size={14} strokeWidth={1.75} className="animate-spin" />, u.total ? `Téléchargement ${Math.round((u.done / u.total) * 100)} %` : "Téléchargement…", "Téléchargement de la mise à jour"]
    : u.kind === "ready" ? [<CircleArrowUp key="i" size={14} strokeWidth={1.75} />, `Redémarrer pour ${u.version}`, "Mise à jour prête : redémarrer pour l’installer"]
    : u.kind === "installing" ? [<LoaderCircle key="i" size={14} strokeWidth={1.75} className="animate-spin" />, "Installation…", "L’IDE redémarre pour installer la mise à jour"]
    : u.kind === "incomplete" ? [<TriangleAlert key="i" size={14} strokeWidth={1.75} />, `Mise à jour ${u.version} non terminée`, "La dernière installation n’a pas abouti"]
    : [null, "", ""];
  if (!icon) return null;
  return (
    <Tooltip label={tip as string}>
      <button type="button" className={item} onClick={open}>{icon}{text}</button>
    </Tooltip>
  );
}
