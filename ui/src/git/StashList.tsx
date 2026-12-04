import { useEffect, useState } from "react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitStash } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { Section } from "./ChangesList";
import type { GitStatus } from "./gitStore";

/** « Stash » (jet-01: `stash@{0}` then its message): appliquer, extraire, supprimer (confirmed). Read again with each
 * status. */
export function StashList({ status }: { status: GitStatus }) {
  const { windowLabel } = useWorkbench();
  const run = useRunOp();
  const menu = useContextMenu();
  const [stashes, setStashes] = useState<GitStash[]>([]);
  // The status counts them: read again only when that changes.
  useEffect(() => void core.gitStashes(windowLabel).then(setStashes, () => setStashes([])), [status.stashCount, windowLabel]);
  if (!stashes.length) return null;
  const items = (s: GitStash): MenuEntry[] => [
    { type: "item", key: "apply", label: "Appliquer", onSelect: () => void run({ kind: "stashApply", index: s.index, pop: false }) },
    { type: "item", key: "pop", label: "Extraire (appliquer et supprimer)", onSelect: () => void run({ kind: "stashApply", index: s.index, pop: true }) },
    { type: "separator", key: "s" },
    { type: "item", key: "drop", label: "Supprimer", danger: true, onSelect: () => void run({ kind: "stashDrop", index: s.index }) },
  ];
  return (
    <Section title="Stash" count={stashes.length}>
      {stashes.map((s) => (
        <div
          key={s.oid}
          role="listitem"
          tabIndex={0}
          title="Clic droit : appliquer, extraire, supprimer"
          onDoubleClick={() => void run({ kind: "stashApply", index: s.index, pop: false })}
          onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, items(s)); }}
          className="flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-7 pr-2.5 text-[12.5px] text-text-muted hover:bg-surface-hover"
        >
          <span className="font-mono text-[11px]">stash@{`{${s.index}}`}</span>
          <span className="min-w-0 truncate">{s.message.replace(/^On [^:]+: /, "")}</span>
        </div>
      ))}
      {menu.element}
    </Section>
  );
}
