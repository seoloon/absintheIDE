import { useEffect, useState } from "react";
import { AppWindow, ChevronDown, Copy, GitBranch } from "lucide-react";
import { DropdownMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { Mark } from "../brand/Mark";
import { core, type RecentProject } from "../lib/core";
import { useWorkbench } from "./context";
import { chooseAndOpenProject, confirmLoss } from "./openProject";
import { resetLayout } from "../dock/sync";
import { useShortcutLabel } from "./shortcuts";
import { DebugToolbar } from "../debug/DebugToolbar";
import { BranchPicker } from "../git/BranchPicker";
import { useGit } from "../git/gitStore";

const island = "flex h-9 items-center gap-1 rounded-lg border border-border bg-surface px-2 shadow-float";

/** Title bar (design jet-01): sign + project switcher, window count, native window controls. */
export function TitleRow({ windowCount }: { windowCount: number }) {
  const { windowLabel, workspace, dock } = useWorkbench();
  const dialogs = useDialogs();
  const label = useShortcutLabel();
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const git = useGit().info?.status;
  useEffect(() => void core.recentProjects().then(setRecent), []);

  const projectItems: MenuEntry[] = [
    { type: "item", key: "open", label: "Ouvrir un dossier…", onSelect: () => void chooseAndOpenProject(windowLabel, true, dialogs) },
    ...(recent.filter((r) => r.path !== workspace.root).length
      ? [{ type: "separator", key: "s" } as MenuEntry, { type: "label", key: "rl", label: "Projets récents" } as MenuEntry]
      : []),
    ...recent
      .filter((r) => r.path !== workspace.root)
      .slice(0, 8)
      .map((r): MenuEntry => ({ type: "item", key: r.path, label: r.name, onSelect: () => void chooseAndOpenProject(windowLabel, true, dialogs, r.path) })),
    { type: "separator", key: "s2" },
    { type: "item", key: "reset", label: "Réinitialiser la disposition", disabled: !dock, onSelect: () => void (dock && resetLayout(dock, windowLabel)) },
    {
      type: "item", key: "close", label: "Fermer le projet",
      onSelect: async () => {
        const check = await core.closeProject(windowLabel, false);
        if ((check.dirty.length || check.running.length) && (await confirmLoss(dialogs, check.dirty, check.running))) await core.closeProject(windowLabel, true);
      },
    },
  ];

  return (
    <div className="flex items-stretch">
      <div data-tauri-drag-region className="m-3 mb-0 flex flex-1 items-center gap-2">
        <div className={`${island} min-w-0`}>
          {/* The sign opens the home window (project picker, as at launch); the name opens the project menu. */}
          <Tooltip label="Ouvrir l’accueil" side="bottom">
            <button type="button" onClick={() => void core.openHomeWindow()} aria-label="Ouvrir l’accueil" className="flex size-7 shrink-0 items-center justify-center rounded-md hover:bg-surface-hover">
              <Mark size={20} className="text-text" />
            </button>
          </Tooltip>
          <span className="mx-1 h-4 w-px shrink-0 bg-border" />
          <DropdownMenu
            items={projectItems}
            trigger={(open) => (
              <span className="flex min-w-0 items-center">
                <Tooltip label={workspace.root} side="bottom">
                  <button type="button" onClick={open} className="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-2 text-[13px] font-semibold hover:bg-surface-hover">
                    <span className="truncate">{workspace.name}</span>
                    <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
                  </button>
                </Tooltip>
              </span>
            )}
          />
          {git && (
            <BranchPicker trigger={(open) => (
              <Tooltip label="Branche : basculer, créer, fusionner…" side="bottom">
                <button type="button" onClick={open} className="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-2 text-xs text-text-muted hover:bg-surface-hover hover:text-text max-[900px]:hidden">
                  <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />
                  <span className="truncate">{git.branch ?? `HEAD détaché (${git.oid?.slice(0, 7) ?? "?"})`}</span>
                  <ChevronDown size={14} strokeWidth={1.75} className="shrink-0" />
                </button>
              </Tooltip>
            )} />
          )}
        </div>
        <DebugToolbar className={`${island} min-w-0`} />
        <div data-tauri-drag-region className="flex-1 self-stretch" />
        <div className={island}>
          <Tooltip label="Nouvelle fenêtre" shortcut={label("newWindow")} side="bottom">
            <button
              type="button"
              aria-label="Nouvelle fenêtre"
              onClick={() => void core.newWindow(windowLabel)}
              className="flex h-7 items-center gap-1.5 rounded-md px-2 text-xs text-text-muted hover:bg-surface-hover hover:text-text"
            >
              {windowCount > 1 ? <Copy size={14} strokeWidth={1.75} /> : <AppWindow size={14} strokeWidth={1.75} />}
              <span className="max-[720px]:hidden">{windowCount > 1 ? `${windowCount} fenêtres` : "1 fenêtre"}</span>
            </button>
          </Tooltip>
        </div>
      </div>
      <TitleBar />
    </div>
  );
}
