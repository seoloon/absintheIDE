import { memo, useMemo, useState } from "react";
import { Check, ChevronRight, Copy, FileText, LoaderCircle, X } from "lucide-react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { copyText, useFail } from "../lib/clipboard";
import { baseName } from "../lib/paths";
import { shownCommand, type Block, type ToolContent, type ToolKind } from "./conversation";
import { tr } from "../lib/i18n.ts";

type Tool = Extract<Block, { kind: "tool" }>;

/** The kind of a tool call, in French (ACP `ToolKind`). */
export const KIND_LABEL: Record<ToolKind, string> = {
  read: tr("toolBlock.read"), edit: tr("toolBlock.edit"), delete: tr("toolBlock.delete"), move: tr("toolBlock.move"), search: tr("toolBlock.search"),
  execute: tr("toolBlock.command"), think: tr("toolBlock.thinking"), fetch: tr("toolBlock.network_access"), switch_mode: tr("toolBlock.mode_change"), other: tr("toolBlock.tool"),
};

/** Output and diffs past this many lines are cut (« Afficher tout »). */
const CUT = 12;

/** The changed lines of a diff: the common start and end left out, the rest as `-` then `+` lines. */
export function diffLines(oldText: string | null, newText: string): { sign: "-" | "+"; text: string }[] {
  const a = oldText === null ? [] : oldText.replace(/\n$/, "").split("\n");
  const b = newText.replace(/\n$/, "").split("\n");
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  return [
    ...a.slice(start, a.length - end).map((text) => ({ sign: "-" as const, text })),
    ...b.slice(start, b.length - end).map((text) => ({ sign: "+" as const, text })),
  ];
}

export function DiffLines({ lines }: { lines: { sign: "-" | "+"; text: string }[] }) {
  return (
    <div className="whitespace-pre font-mono text-[11px] leading-[18px]">
      {lines.map((l, i) => (
        <div key={i} className={`overflow-hidden text-ellipsis px-2.5 ${l.sign === "-" ? "bg-[var(--absinthe-diff-removed-bg)] text-danger" : "bg-[var(--absinthe-diff-added-bg)] text-accent"}`}>
          {l.sign}   {l.text}
        </div>
      ))}
    </div>
  );
}

/** The text of a tool's output (its `content` blocks). */
const outputOf = (content: ToolContent[]) => content.flatMap((c) => (c.type === "content" && c.content.type === "text" ? [c.content.text ?? ""] : [])).join("\n");
function Cut({ lines, children }: { lines: number; children: (all: boolean) => React.ReactNode }) {
  const [all, setAll] = useState(false);
  return (
    <>
      {children(all)}
      {lines > CUT && !all && (
        <button type="button" onClick={() => setAll(true)} className="px-2.5 py-1 text-left text-[11px] text-text-muted hover:text-text">
          {tr("toolBlock.show_all")}{lines}{" "}{tr("toolBlock.lines")}
        </button>
      )}
    </>
  );
}

/** A tool call (conception phase 4 §10): folded to one line (✓ done, turning while it runs, ✗ failed), its kind,
 * title and `+a −r`; unfolded, its locations (each opens the project's file), diffs and output in monospace, cut past
 * CUT lines. Right click: copy the command, open the file, copy the output. */
export const ToolBlock = memo(function ToolBlock({ tool, openLocation }: { tool: Tool; openLocation: (path: string, line?: number) => void }) {
  const [open, setOpen] = useState(false);
  const menu = useContextMenu();
  const fail = useFail();
  // Whole-file diffs: computed again only when the call's content changes.
  const { diffs, added, removed, output } = useMemo(() => {
    const diffs = tool.content.filter((c): c is Extract<ToolContent, { type: "diff" }> => c.type === "diff").map((d) => diffLines(d.oldText, d.newText));
    const added = diffs.flat().filter((l) => l.sign === "+").length;
    return { diffs, added, removed: diffs.flat().length - added, output: outputOf(tool.content) };
  }, [tool.content]);
  const shown = tool.toolKind === "execute" ? shownCommand(tool.rawInput, undefined) : null;
  const command = shown?.read ? shown.text : null;
  const items: MenuEntry[] = [
    ...(command ? [{ type: "item", icon: Copy, key: "cmd", label: tr("toolBlock.copy_command"), onSelect: () => void copyText(command, fail) } as MenuEntry] : []),
    ...(tool.locations[0] ? [{ type: "item", icon: FileText, key: "open", label: tr("toolBlock.open_file"), onSelect: () => openLocation(tool.locations[0].path, tool.locations[0].line) } as MenuEntry] : []),
    ...(output ? [{ type: "item", icon: Copy, key: "out", label: tr("toolBlock.copy_output"), onSelect: () => void copyText(output, fail) } as MenuEntry] : []),
  ];
  const Icon = tool.status === "completed" ? Check : tool.status === "failed" ? X : LoaderCircle;
  const state = tool.status === "completed" ? tr("toolBlock.done") : tool.status === "failed" ? tr("toolBlock.failed") : "en cours";
  return (
    <div className="overflow-hidden rounded-[10px] border border-border bg-surface-raised" onContextMenu={(e) => items.length && menu.open(e, items)}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex h-8 w-full items-center gap-2 px-2.5 text-left text-[12px] hover:bg-surface-hover"
      >
        <Icon size={14} strokeWidth={1.75} aria-label={state} className={`shrink-0 ${tool.status === "completed" ? "text-accent" : tool.status === "failed" ? "text-danger" : "animate-spin text-text-muted"}`} />
        <span className="shrink-0 text-text-muted">{KIND_LABEL[tool.toolKind]}</span>
        <span className="min-w-0 flex-1 truncate">{tool.title || command || "—"}</span>
        {added > 0 && <span className="shrink-0 font-mono text-[11px] text-accent">+{added}</span>}
        {removed > 0 && <span className="shrink-0 font-mono text-[11px] text-danger">−{removed}</span>}
        <ChevronRight size={14} strokeWidth={1.75} className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`} />
      </button>
      {open && (
        <div className="flex flex-col border-t border-border bg-surface">
          {tool.locations.length > 0 && (
            <div className="flex flex-wrap gap-1.5 px-2.5 py-1.5">
              {tool.locations.map((l, i) => (
                <button key={i} type="button" title={l.path} onClick={() => openLocation(l.path, l.line)} className="font-mono text-[11px] text-text-muted underline decoration-border underline-offset-2 hover:text-text">
                  {baseName(l.path)}{l.line != null ? `:${l.line}` : ""}
                </button>
              ))}
            </div>
          )}
          {shown?.text && (
            <div className="flex flex-col gap-0.5 border-t border-border px-2.5 py-1.5">
              <span className="whitespace-pre-wrap break-all font-mono text-[11px] text-text">{shown.text}</span>
              {!shown.read && <span className="text-[11px] text-text-muted">{tr("toolBlock.command_not_read_by_the")}</span>}
            </div>
          )}
          {diffs.map((lines, i) => {
            return (
              <div key={i} className="flex flex-col border-t border-border py-1">
                <Cut lines={lines.length}>{(all) => <DiffLines lines={all ? lines : lines.slice(0, CUT)} />}</Cut>
              </div>
            );
          })}
          {output && (
            <div className="flex flex-col border-t border-border py-1">
              <Cut lines={output.split("\n").length}>
                {(all) => <pre className="overflow-x-auto px-2.5 font-mono text-[11px] leading-[18px] text-text">{all ? output : output.split("\n").slice(0, CUT).join("\n")}</pre>}
              </Cut>
            </div>
          )}
          {tool.content.some((c) => c.type === "terminal") && <div className="border-t border-border px-2.5 py-1.5 text-[11px] text-text-muted">{tr("toolBlock.output_in_the_agent_s")}</div>}
        </div>
      )}
      {menu.element}
    </div>
  );
});
