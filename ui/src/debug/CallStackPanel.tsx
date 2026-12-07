import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { copyText, useFail } from "../lib/clipboard";
import { baseName, relativePath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { selectFrame, useDebug, type Frame } from "./session";
import { Copy } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** A frame as one line of « Copier la pile »: `name (file:line)`. */
export const frameText = (f: Frame, root: string) => `${f.name}${f.source?.path ? ` (${relativePath(f.source.path, root)}:${f.line})` : f.source?.name ? ` (${f.source.name})` : ""}`;

/** « Pile d’appels »: the stopped thread's frames, the chosen one highlighted; a click shows that frame (its line in
 * the editor, its variables). */
export function CallStackPanel() {
  const { workspace } = useWorkbench();
  const v = useDebug();
  const menu = useContextMenu();
  const fail = useFail();
  const stack = v.frames.map((f) => frameText(f, workspace.root)).join("\n");
  const items = (f?: Frame): MenuEntry[] => [
    ...(f ? [{ type: "item", icon: Copy, key: "frame", label: tr("callStackPanel.copy_this_line"), onSelect: () => void copyText(frameText(f, workspace.root), fail) } as MenuEntry] : []),
    { type: "item", icon: Copy, key: "stack", label: tr("callStackPanel.copy_stack"), disabled: !stack, onSelect: () => void copyText(stack, fail) },
  ];

  return (
    <div role="list" aria-label={tr("callStackPanel.call_stack")} className="min-h-0 flex-1 overflow-y-auto overflow-x-hidden px-2 pb-2" onContextMenu={(e) => { if (e.target === e.currentTarget) menu.open(e, items()); }}>
      {!v.frames.length && (
        <p className="px-2 py-1 text-[12.5px] text-text-muted" onContextMenu={(e) => menu.open(e, items())}>
          {v.sessions.length ? tr("callStackPanel.the_program_is_running") : tr("callStackPanel.no_debug_session")}
        </p>
      )}
      {v.frames.map((f) => {
        const chosen = v.frame?.id === f.id;
        const file = f.source?.path ? baseName(f.source.path) : f.source?.name;
        return (
          <button
            key={f.id}
            type="button"
            role="listitem"
            aria-current={chosen || undefined}
            title={f.source?.path ? `${relativePath(f.source.path, workspace.root)}:${f.line}` : undefined}
            onClick={() => selectFrame(f)}
            onContextMenu={(e) => menu.open(e, items(f))}
            className={`flex h-[var(--absinthe-row)] w-full items-center gap-2 whitespace-nowrap rounded-[6px] px-2 text-left text-[12.5px] hover:bg-surface-hover ${chosen ? "bg-accent-muted hover:bg-accent-muted" : ""} ${f.presentationHint === "subtle" || !f.source?.path ? "text-text-muted" : ""}`}
          >
            <span className="min-w-0 truncate font-mono text-[12px]">{f.name}</span>
            {file && <span className="ml-auto shrink-0 text-[11.5px] text-text-muted">{file}:{f.line}</span>}
          </button>
        );
      })}
      {menu.element}
    </div>
  );
}
