import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import { useShortcutLabel } from "../workbench/shortcuts";
import { useProject } from "./projectStore";
import { runItems, taskLabel } from "./runConfigs";
import { useRunActions } from "./RunWidget";
import { ExternalLink, Square, SquareTerminal } from "lucide-react";

const button = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted hover:bg-surface-hover hover:text-text";

/** The status bar's running tasks (jet-01: « ● tauri dev · :1420 »). Click: the address in the browser (else the task's
 * terminal); right click: Ouvrir, Afficher le terminal, Arrêter. */
export function TaskStatus() {
  const project = useProject();
  const actions = useRunActions();
  const menu = useContextMenu();
  const label = useShortcutLabel();
  const fail = useFail();
  const items = runItems(project.profile, project.runs);
  const running = project.tasks.filter((t) => t.running);
  if (!running.length) return null;
  return (
    <>
      {running.map((t) => {
        const terminal = () => actions.showTerminal(t.term) || fail("Le terminal de cette tâche est affiché dans une autre fenêtre.");
        const open = () => (t.url ? void openUrl(t.url).catch(fail) : terminal());
        const entries: MenuEntry[] = [
          ...(t.url ? [{ type: "item", icon: ExternalLink, key: "open", label: `Ouvrir ${t.url}`, onSelect: open } as MenuEntry] : []),
          { type: "item", icon: SquareTerminal, key: "terminal", label: "Afficher le terminal", onSelect: terminal },
          { type: "item", icon: Square, key: "stop", label: "Arrêter", shortcut: label("stopTask"), onSelect: () => actions.stop(t.task) },
        ];
        return (
          <Tooltip key={t.task} label={t.url ? `Ouvrir ${t.url} dans le navigateur (clic droit : arrêter, afficher le terminal)` : "Afficher le terminal (clic droit : arrêter)"}>
            <button type="button" className={button} onClick={open} onContextMenu={(e) => menu.open(e, entries)}>
              <span className="size-1.5 shrink-0 rounded-full bg-accent" />
              {taskLabel(t, items)}
            </button>
          </Tooltip>
        );
      })}
      {menu.element}
    </>
  );
}
