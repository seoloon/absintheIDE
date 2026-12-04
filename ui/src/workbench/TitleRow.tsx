import { useEffect, useState } from "react";
import { AppWindow, ChevronDown, Copy, GitBranch, Search } from "lucide-react";
import { DropdownMenu, Kbd, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { Mark } from "../brand/Mark";
import { core, type RecentProject } from "../lib/core";
import { useWorkbench } from "./context";
import { chooseAndOpenProject } from "./openProject";
import { isMac } from "./keymap";
import { commandEntry } from "../commands/builtin";
import { useShortcutLabel } from "./shortcuts";
import { DebugToolbar } from "../debug/DebugToolbar";
import { BranchPicker } from "../git/BranchPicker";
import { useGit } from "../git/gitStore";

const island = "flex h-9 items-center gap-1 rounded-lg border border-border bg-surface px-2 shadow-float";

/** Title bar (design jet-01): sign + project switcher, window count, native window controls. */
export function TitleRow({ windowCount }: { windowCount: number }) {
  const { windowLabel, workspace, openPalette } = useWorkbench();
  const dialogs = useDialogs();
  const label = useShortcutLabel();
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const git = useGit().info?.status;
  useEffect(() => void core.recentProjects().then(setRecent), []);

  const projectItems: MenuEntry[] = [
    commandEntry("shortcut.openProject", label),
    ...(recent.filter((r) => r.path !== workspace.root).length
      ? [{ type: "separator", key: "s" } as MenuEntry, { type: "label", key: "rl", label: "Projets récents" } as MenuEntry]
      : []),
    ...recent
      .filter((r) => r.path !== workspace.root)
      .slice(0, 8)
      .map((r): MenuEntry => ({ type: "item", key: r.path, label: r.name, onSelect: () => void chooseAndOpenProject(windowLabel, true, dialogs, r.path) })),
    { type: "separator", key: "s2" },
    commandEntry("project.resetLayout", label),
    commandEntry("project.close", label),
  ];
  const paletteKeys = label("palette");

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
        {/* The palette's visible entry (jet-01): centred in the free space, which still drags the window. */}
        <div data-tauri-drag-region className="flex min-w-0 flex-1 justify-center self-stretch">
          <Tooltip label="Fichiers, commandes, scripts, symboles, projets" shortcut={paletteKeys} side="bottom">
            <button
              type="button"
              onClick={() => openPalette("all")}
              className="flex h-10 w-full min-w-0 max-w-[460px] items-center gap-2.5 self-center rounded-[12px] border border-border bg-surface pl-3.5 pr-2 text-[13px] text-text-muted shadow-float hover:text-text max-[720px]:hidden"
            >
              <Search size={16} strokeWidth={1.75} className="shrink-0" />
              <span className="min-w-0 flex-1 truncate text-left">Rechercher ou lancer une commande</span>
              <span className="flex shrink-0 gap-[3px]">{(isMac ? Array.from(paletteKeys) : paletteKeys.split("+")).map((k, i) => <Kbd key={i} keys={[k]} />)}</span>
            </button>
          </Tooltip>
        </div>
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
