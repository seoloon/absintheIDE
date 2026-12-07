import { useEffect, useState } from "react";
import { AppWindow, ChevronDown, Copy, FolderClock, GitBranch, LayoutPanelLeft, Search, Sparkles, X } from "lucide-react";
import { DropdownMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { WindowControls } from "@coresys/cscl-ui/tauri";
import { Mark } from "../brand/Mark";
import { core, type RecentProject } from "../lib/core";
import { useWorkbench } from "./context";
import { chooseAndOpenProject } from "./openProject";
import { Keys } from "../lib/Keys";
import { commandEntry } from "../commands/builtin";
import { useShortcutLabel } from "./shortcuts";
import { DebugToolbar } from "../debug/DebugToolbar";
import { BranchPicker } from "../git/BranchPicker";
import { useGit } from "../git/gitStore";
import { applyPreset, presetOf, type Preset } from "../agents/layoutPreset";
import { useFail } from "../lib/clipboard";
import { tr } from "../lib/i18n.ts";

/** Every title-row island (jet-01 Main): 40 px high, radius 12, the panels' border and shadow, 6 px inside. Islands
 * never drag the window (`data-tauri-drag-region="false"`); every free pixel of the row around them does. A lone
 * button (the palette's) needs no attribute: Tauri never drags from a button. */
const shell = "flex h-10 min-w-0 rounded-[12px] border border-border bg-surface shadow-float";
export const island = `${shell} items-center gap-0.5 px-1.5`;

/** The window's title row (jet-01: 10 px from the top, 12 px from the sides, 8 px between islands). The whole row is
 * a drag region (`deep`: the margins, the gaps, the space around the palette), double-click maximises / restores. */
export function TitleRowFrame({ children }: { children: React.ReactNode }) {
  return (
    <div data-tauri-drag-region="deep" className="flex h-[50px] shrink-0 items-center gap-2 px-3 pt-2.5">
      {children}
    </div>
  );
}

/** Minimise, maximise, close in their own island at the far right, the same height as the others (jet-01). */
export function WindowControlsIsland() {
  return (
    <div data-tauri-drag-region="false" className={`${shell} shrink-0 items-stretch overflow-hidden`}>
      <WindowControls labels={{ minimize: tr("titleRow.minimize"), maximize: tr("titleRow.maximize"), restore: tr("titleRow.restore"), close: tr("titleRow.close") }} />
    </div>
  );
}

/** Title bar (design jet-01): sign + project switcher and branch, run island, palette field, window count, window
 * controls. As the window narrows (minimum 720 px): window count text, then the palette field becomes its icon and the
 * branch name shortens, then the branch and run configuration names go (their tooltips keep them); names truncate
 * before the palette field gets narrower than 240 px. */
export function TitleRow({ windowCount }: { windowCount: number }) {
  const { windowLabel, workspace, dock, openPalette } = useWorkbench();
  const dialogs = useDialogs();
  const label = useShortcutLabel();
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const git = useGit().info?.status;
  useEffect(() => void core.recentProjects().then(setRecent), []);
  // « Disposition »: the window's layout (« Agents » while the sessions column is open).
  const fail = useFail();
  const [preset, setPreset] = useState<Preset>("code");
  useEffect(() => {
    if (!dock) return;
    const read = () => setPreset(presetOf(dock));
    read();
    const sub = dock.onDidLayoutChange(read);
    return () => sub.dispose();
  }, [dock]);
  const layoutItems: MenuEntry[] = ([["code", "Code", LayoutPanelLeft], ["agents", "Agents", Sparkles]] as const).map(([id, name, icon]): MenuEntry => ({
    type: "item", icon, key: id, label: name, disabled: !dock, onSelect: () => dock && void applyPreset(dock, windowLabel, id).catch(fail),
  }));

  const others = recent.filter((r) => r.path !== workspace.root);
  const projectItems: MenuEntry[] = [
    commandEntry("shortcut.openProject", label),
    ...(recent.filter((r) => r.path !== workspace.root).length
      ? [{ type: "separator", key: "s" } as MenuEntry, { type: "label", key: "rl", label: tr("titleRow.recent_projects") } as MenuEntry]
      : []),
    ...recent
      .filter((r) => r.path !== workspace.root)
      .slice(0, 8)
      .map((r): MenuEntry => ({ type: "item", icon: FolderClock, key: r.path, label: r.name, onSelect: () => void chooseAndOpenProject(windowLabel, true, dialogs, r.path) })),
    ...(others.length
      ? [{
          type: "submenu", key: "forget", label: tr("titleRow.remove_from_recent_projects"), icon: X,
          items: others.map((r): MenuEntry => ({ type: "item", icon: X, key: `forget:${r.path}`, label: r.name, onSelect: () => {
            setRecent((v) => v.filter((p) => p.path !== r.path));
            void core.forgetRecentProject(r.path);
          } })),
        } as MenuEntry]
      : []),
    { type: "separator", key: "s2" },
    commandEntry("project.resetLayout", label, { disabled: !dock }),
    commandEntry("project.close", label),
  ];
  const paletteKeys = label("palette");
  const paletteLabel = tr("titleRow.palette_hint");
  const branch = git ? git.branch ?? tr("titleRow.detached_head", { value: git.oid?.slice(0, 7) ?? "?" }) : "";

  return (
    <TitleRowFrame>
      <div data-tauri-drag-region="false" className={`${shell} items-center gap-0.5 pl-2.5 pr-1.5`}>
        {/* The sign opens the home window (project picker, as at launch); the name opens the project menu. */}
        <Tooltip label={tr("titleRow.open_home")} side="bottom">
          <button type="button" onClick={() => void core.openHomeWindow()} aria-label={tr("titleRow.open_home")} className="flex size-7 shrink-0 items-center justify-center rounded-md hover:bg-surface-hover">
            <Mark size={24} className="text-text" />
          </button>
        </Tooltip>
        <span className="mx-1.5 h-[18px] w-px shrink-0 bg-border" />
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
            <Tooltip label={tr("titleRow.branch_switch_create_merge", { branch })} side="bottom">
              <button type="button" aria-label={tr("titleRow.branch", { branch })} onClick={open} className="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-2 text-xs text-text-muted hover:bg-surface-hover hover:text-text">
                <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />
                <span className="max-w-[200px] truncate max-[1024px]:max-w-[110px] max-[860px]:hidden">{branch}</span>
                <ChevronDown size={14} strokeWidth={1.75} className="shrink-0" />
              </button>
            </Tooltip>
          )} />
        )}
      </div>
      <DebugToolbar className={island} />
      {/* The palette's visible entry (jet-01): centred in the free space, which still drags the window. */}
      <div className="flex min-w-[240px] flex-1 justify-center max-[1024px]:min-w-0">
        <Tooltip label={paletteLabel} shortcut={paletteKeys} side="bottom">
          <button
            type="button"
            onClick={() => openPalette("all")}
            className="flex h-10 w-full min-w-0 max-w-[460px] items-center gap-2.5 rounded-[12px] border border-border bg-surface pl-3.5 pr-2 text-[13px] text-text-muted shadow-float hover:text-text max-[1024px]:hidden"
          >
            <Search size={16} strokeWidth={1.75} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate text-left">{tr("titleRow.search_or_run_a_command")}</span>
            <Keys label={paletteKeys} />
          </button>
        </Tooltip>
        <Tooltip label={paletteLabel} shortcut={paletteKeys} side="bottom">
          <button
            type="button"
            aria-label={tr("titleRow.search_or_run_a_command")}
            onClick={() => openPalette("all")}
            className="hidden size-10 shrink-0 items-center justify-center rounded-[12px] border border-border bg-surface text-text-muted shadow-float hover:text-text max-[1024px]:flex"
          >
            <Search size={16} strokeWidth={1.75} />
          </button>
        </Tooltip>
      </div>
      <div data-tauri-drag-region="false" className={`${island} shrink-0`}>
        <DropdownMenu
          items={layoutItems}
          align="end"
          trigger={(open) => (
            <Tooltip label={tr("titleRow.layout_code_the_editors_or")} side="bottom">
              <button type="button" aria-label={tr("titleRow.layout", { value: preset === "agents" ? "Agents" : "Code" })} onClick={open} className="flex h-7 items-center gap-1.5 rounded-md px-2 text-xs text-text-muted hover:bg-surface-hover hover:text-text">
                <LayoutPanelLeft size={14} strokeWidth={1.75} />
                <span className="whitespace-nowrap max-[1180px]:hidden">{tr("titleRow.layout_2")}{" "}{preset === "agents" ? "Agents" : "Code"}</span>
                <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 max-[1180px]:hidden" />
              </button>
            </Tooltip>
          )}
        />
        <Tooltip label={windowCount > 1 ? tr("titleRow.new_window_open", { windowCount }) : tr("titleRow.new_window")} shortcut={label("newWindow")} side="bottom">
          <button
            type="button"
            aria-label={tr("titleRow.new_window")}
            onClick={() => void core.newWindow(windowLabel)}
            className="flex h-7 items-center gap-1.5 rounded-md px-2 text-xs text-text-muted hover:bg-surface-hover hover:text-text"
          >
            {windowCount > 1 ? <Copy size={14} strokeWidth={1.75} /> : <AppWindow size={14} strokeWidth={1.75} />}
            <span className="whitespace-nowrap max-[1180px]:hidden">{windowCount > 1 ? tr("titleRow.windows", { windowCount }) : tr("titleRow.1_window")}</span>
          </button>
        </Tooltip>
      </div>
      <WindowControlsIsland />
    </TitleRowFrame>
  );
}
