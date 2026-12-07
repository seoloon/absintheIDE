import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import { useShortcutLabel } from "../workbench/shortcuts";
import { useProject } from "./projectStore";
import { runItems, taskLabel } from "./runConfigs";
import { useRunActions } from "./RunWidget";
import { ExternalLink, Square, SquareTerminal } from "lucide-react";
import { tr } from "../lib/i18n.ts";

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
        const terminal = () => actions.showTerminal(t.term) || fail(tr("taskStatus.this_task_s_terminal_is"));
        const open = () => (t.url ? void openUrl(t.url).catch(fail) : terminal());
        const entries: MenuEntry[] = [
          ...(t.url ? [{ type: "item", icon: ExternalLink, key: "open", label: tr("taskStatus.open", { url: t.url }), onSelect: open } as MenuEntry] : []),
          { type: "item", icon: SquareTerminal, key: "terminal", label: tr("taskStatus.show_terminal"), onSelect: terminal },
          { type: "item", icon: Square, key: "stop", label: tr("taskStatus.stop"), shortcut: label("stopTask"), onSelect: () => actions.stop(t.task) },
        ];
        return (
          <Tooltip key={t.task} label={t.url ? tr("taskStatus.open_in_the_browser_right", { url: t.url }) : tr("taskStatus.show_terminal_right_click_stop")}>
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
