import { useMemo, useSyncExternalStore } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { IDockviewPanelHeaderProps } from "dockview-react";
import { Eye, FolderTree, Settings2, Terminal, X } from "lucide-react";
import { Badge, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { fileType } from "../lib/fileType";
import { docStatus, subscribeDocStatus } from "../editor/docStatus";
import type { PanelInfo } from "./types";
import { closePanelSafely } from "./closePanel";
import { useWorkbench } from "../workbench/context";
import { diagnosticsStore, useDiagnosticsVersion } from "../lsp/clients";
import { countProblems } from "../lsp/problems";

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
  const dialogs = useDialogs();
  const id = props.api.id;
  const self = getCurrentWebviewWindow().label;
  const info = props.params.info;
  const doc = info?.kind.type === "editor" ? info.kind.doc : -1;
  const dirty = useSyncExternalStore(subscribeDocStatus, () => docStatus(doc)).dirty;
  const title = info?.title ?? props.api.title ?? "";
  const type = info?.kind.type === "editor" ? fileType(title) : null;

  const closeTab = () => closePanelSafely(self, { id, title, close: () => props.api.close() }, dialogs);

  const onContextMenu = async (e: React.MouseEvent) => {
    e.preventDefault();
    const pos = { clientX: e.clientX, clientY: e.clientY, preventDefault() {} };
    const others = await core.siblingWindows(self);
    const items: MenuEntry[] = [
      { type: "label", key: "l", label: "Envoyer vers la fenêtre…" },
      ...others.map((w): MenuEntry => ({ type: "item", key: w, label: w, onSelect: () => void core.movePanel(id, self, w, null) })),
      {
        type: "item", key: "new", label: "Nouvelle fenêtre",
        onSelect: async () => {
          const w = await core.newWindow(self, false);
          await core.movePanel(id, self, w, null);
        },
      },
      { type: "separator", key: "s" },
      { type: "item", key: "close", label: "Fermer", onSelect: () => void closeTab() },
    ];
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
      <span className="truncate">{title}</span>
      {info?.kind.type === "problems" && <ProblemCounts />}
      <button
        type="button"
        aria-label={dirty ? `Fermer ${title} (non enregistré)` : `Fermer ${title}`}
        className="relative flex size-4 shrink-0 items-center justify-center rounded text-text-muted hover:bg-surface-hover hover:text-text"
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => { e.stopPropagation(); void closeTab(); }}
      >
        {dirty && <span className="absolute size-2 rounded-full bg-text group-hover/tab:hidden" />}
        <X size={12} strokeWidth={1.75} className={dirty ? "hidden group-hover/tab:block" : "opacity-0 group-hover/tab:opacity-100"} />
      </button>
      {menu.element}
    </div>
  );
}
