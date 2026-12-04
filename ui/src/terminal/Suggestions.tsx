import { useEffect, useRef } from "react";
import { File, Flag, Folder, GitBranch, History, Play, SquareChevronRight, Variable, type LucideIcon } from "lucide-react";
import type { TermSuggestion } from "../lib/core";

const ICONS: Record<TermSuggestion["kind"], LucideIcon> = {
  subcommand: SquareChevronRight, option: Flag, argument: Variable, script: Play, path: File, branch: GitBranch, history: History,
};

/** Where the menu goes, in the terminal's box: `top` (below the cursor's line) or `bottom` (above it). */
export interface MenuPlace { left: number; top?: number; bottom?: number }

/** The terminal's suggestions, rendered as the editor's completion list: an icon per kind, the label, the detail on
 * the right; the selected row in the accent. The keys are the terminal's (`TerminalPanel`): the menu never takes the
 * focus. */
export function Suggestions({ items, selected, place, onPick, onHover }: {
  items: TermSuggestion[]; selected: number; place: MenuPlace; onPick: (i: number) => void; onHover: (i: number) => void;
}) {
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    list.current?.children[selected]?.scrollIntoView({ block: "nearest" });
  }, [selected, items]);
  return (
    <div
      className="absolute z-20 min-w-[220px] max-w-[min(560px,90%)] overflow-hidden rounded-[10px] border border-border bg-surface-raised text-[12.5px] text-text shadow-float"
      style={{ left: place.left, top: place.top, bottom: place.bottom }}
      // A click must not move the focus out of the terminal.
      onMouseDown={(e) => e.preventDefault()}
    >
      <ul ref={list} role="listbox" aria-label="Suggestions" className="max-h-[232px] overflow-y-auto p-1 font-mono">
        {items.map((s, i) => {
          const Icon = s.kind === "path" && s.label.endsWith("/") ? Folder : ICONS[s.kind];
          return (
            <li
              key={`${s.kind}:${s.insert}`}
              role="option"
              aria-selected={i === selected}
              className={`flex h-[22px] cursor-pointer items-center gap-2 rounded-[6px] px-2 ${i === selected ? "bg-accent-muted text-text" : ""}`}
              onMouseMove={() => i !== selected && onHover(i)}
              onClick={() => onPick(i)}
            >
              <Icon size={13} strokeWidth={1.75} className="shrink-0 text-text-muted" />
              <span className="truncate">{s.label}</span>
              {s.detail && <span className="ml-auto min-w-0 max-w-[60%] shrink truncate pl-4 font-sans italic text-text-muted">{s.detail}</span>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
