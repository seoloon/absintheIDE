import { useMemo, useSyncExternalStore } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { IDockviewPanelHeaderProps } from "dockview-react";
import { Database, AppWindow, ArrowRightToLine, Copy, CopyX, Eye, FolderTree, GitBranch, GitCompareArrows, Container, History, ListTree, Package, Play, Route, Search, Settings2, SquareArrowOutUpRight, Terminal, X, XSquare } from "lucide-react";
import { Badge, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { fileType } from "../lib/fileType";
import { withRootSeparator } from "../lib/paths";
import { copyText, useFail } from "../lib/clipboard";
import { docStatus, subscribeDocStatus } from "../editor/docStatus";
import type { PanelInfo } from "./types";
import { closePanelSafely } from "./closePanel";
import { useWorkbench } from "../workbench/context";
import { languageId, pluginMenu } from "../plugins/run";
import { useShortcutLabel } from "../workbench/shortcuts";
import { useCompareWith } from "../git/compare";
import { diagnosticsStore, useDiagnosticsVersion } from "../lsp/clients";
import { countProblems } from "../lsp/problems";
import { tr } from "../lib/i18n.ts";

const pill = "h-4 py-0 font-semibold tracking-[0.04em]";

/** « Problèmes » tab counters (jet-01): errors and warnings pills, hidden at zero. */
function ProblemCounts() {
  const { windowLabel, workspace } = useWorkbench();
  const v = useDiagnosticsVersion(windowLabel);
  const counts = useMemo(() => countProblems(diagnosticsStore, workspace.root), [v, workspace.root]);
  return (
    <>
      {counts.error > 0 && <Badge tone="danger" className={pill}>{counts.error}</Badge>}
      {counts.warning > 0 && <Badge tone="attention" className={pill}>{counts.warning}</Badge>}
    </>
  );
}

/** Tab (design jet-01): file-type badge, title, unsaved dot (close button on hover).
 * Right-click "Envoyer vers la fenêtre…" is always available (fallback B of ADR 0004). */
export function Tab(props: IDockviewPanelHeaderProps<{ info: PanelInfo }>) {
  const menu = useContextMenu();
  const compare = useCompareWith();
  const dialogs = useDialogs();
  const { revealFile, workspace, windowLabel } = useWorkbench();
  const shortcut = useShortcutLabel();
  const fail = useFail();
  const id = props.api.id;
  const self = getCurrentWebviewWindow().label;
  const info = props.params.info;
  // The document the tab edits (an editor, or a diff's working copy): its unsaved dot.
  const kind = info?.kind;
  const worktree = kind?.type === "diff" ? [kind.right, kind.left].find((s) => s.kind === "worktree") : undefined;
  const doc = kind?.type === "editor" ? kind.doc : worktree?.kind === "worktree" ? worktree.doc ?? -1 : -1;
  const dirty = useSyncExternalStore(subscribeDocStatus, () => docStatus(doc)).dirty;
  const title = info?.title ?? props.api.title ?? "";
  const type = info?.kind.type === "editor" ? fileType(title) : null;

  const closeTab = () => closePanelSafely(self, { id, title, close: () => props.api.close() }, dialogs);
  // Fermer les autres / à droite / tout: one at a time, each asking before losing work (as « Fermer » does).
  const closeTabs = async (which: "others" | "right" | "all") => {
    const tabs = props.api.group.panels;
    const at = tabs.findIndex((p) => p.id === id);
    const chosen = tabs.filter((p, i) => (which === "all" ? true : which === "others" ? p.id !== id : i > at));
    for (const p of chosen) await closePanelSafely(self, { id: p.id, title: p.title, close: () => p.api.close() }, dialogs);
  };

  const onContextMenu = async (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation(); // the window's selection menu is for zones without their own
    const pos = { clientX: e.clientX, clientY: e.clientY, preventDefault() {} };
    const others = await core.siblingWindows(self);
    const tabs = props.api.group.panels;
    const editorItems = (path: string): MenuEntry[] => [
      { type: "separator", key: "s-path" },
      compare.menu(path),
      compare.history(path),
      { type: "item", icon: Copy, key: "path", label: tr("tab.copy_path"), onSelect: () => void copyText(path, fail) },
      { type: "item", icon: ListTree, key: "reveal", label: tr("tab.reveal_in_the_ide_explorer"), onSelect: () => revealFile(path) },
    ];
    const items: MenuEntry[] = [
      { type: "label", key: "l", label: tr("tab.send_to_window") },
      ...others.map((w): MenuEntry => ({ type: "item", icon: AppWindow, key: w, label: w, onSelect: () => void core.movePanel(id, self, w, null) })),
      {
        type: "item", icon: SquareArrowOutUpRight, key: "new", label: tr("tab.new_window"),
        onSelect: async () => {
          const w = await core.newWindow(self, false);
          await core.movePanel(id, self, w, null);
        },
      },
      ...(info?.kind.type === "editor" ? editorItems(withRootSeparator(info.kind.path, workspace.root)) : []),
      { type: "separator", key: "s" },
      { type: "item", icon: X, key: "close", label: tr("tab.close"), shortcut: shortcut("closeTab"), onSelect: () => void closeTab() },
      { type: "item", icon: CopyX, key: "others", label: tr("tab.close_others"), disabled: tabs.length < 2, onSelect: () => void closeTabs("others") },
      { type: "item", icon: ArrowRightToLine, key: "right", label: tr("tab.close_tabs_to_the_right"), disabled: tabs[tabs.length - 1]?.id === id, onSelect: () => void closeTabs("right") },
      { type: "item", icon: XSquare, key: "all", label: tr("tab.close_all"), onSelect: () => void closeTabs("all") },
    ];
    if (info?.kind.type === "editor") items.push(...pluginMenu("editor-tab", languageId(info.kind.path), { window: windowLabel, file: withRootSeparator(info.kind.path, workspace.root) }));
    menu.open(pos, items);
  };

  return (
    <div
      className="group/tab flex h-full items-center gap-2 text-[12.5px]"
      onContextMenu={onContextMenu}
      onAuxClick={(e) => e.button === 1 && void closeTab()}
      title={info?.kind.type === "editor" ? info.kind.path : title}
    >
      {type && <span className="w-[18px] shrink-0 text-center font-mono text-[10px] font-semibold" style={{ color: type.color }}>{type.label}</span>}
      {info?.kind.type === "terminal" && <Terminal size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "settings" && <Settings2 size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "markdownPreview" && <Eye size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "files" && <FolderTree size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "diff" && <GitCompareArrows size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "history" && <History size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "search" && <Search size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "dependencies" && <Package size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "sqlConsole" && <Database size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "dbExplorer" && <Database size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "docker" && <Container size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "git" && <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "routes" && <Route size={14} strokeWidth={1.75} className="shrink-0" />}
      {info?.kind.type === "debug" && <Play size={14} strokeWidth={1.75} className="shrink-0" />}
      <span className="truncate">{title}</span>
      {info?.kind.type === "problems" && <ProblemCounts />}
      <button
        type="button"
        aria-label={dirty ? tr("tab.close_not_saved", { title }) : tr("tab.close_2", { title })}
        className="relative flex size-4 shrink-0 items-center justify-center rounded text-text-muted hover:bg-surface-hover hover:text-text"
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => { e.stopPropagation(); void closeTab(); }}
      >
        {dirty && <span className="absolute size-2 rounded-full bg-text group-hover/tab:hidden" />}
        <X size={12} strokeWidth={1.75} className={dirty ? "hidden group-hover/tab:block" : "opacity-0 group-hover/tab:opacity-100"} />
      </button>
      {menu.element}
      {compare.element}
    </div>
  );
}
