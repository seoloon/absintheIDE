import { useEffect, useState } from "react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitStash } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { useCompareFiles } from "./compare";
import { Section } from "./ChangesList";
import type { GitStatus } from "./gitStore";
import { ArchiveRestore, GitCompareArrows, PackageOpen, Trash2 } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** « Stash » (jet-01: `stash@{0}` then its message): appliquer, extraire, supprimer (confirmed). Read again with each
 * status. */
export function StashList({ status }: { status: GitStatus }) {
  const { windowLabel } = useWorkbench();
  const run = useRunOp();
  const menu = useContextMenu();
  const [stashes, setStashes] = useState<GitStash[]>([]);
  const { compare, element } = useCompareFiles();
  // The stash's files against the commit it was made on.
  const compareStash = (s: GitStash) => compare(`stash@{${s.index}}`, () => core.gitShow(windowLabel, s.oid).then((d) => d.files.map((f) => f.path)), (path) => [
    { kind: "rev", rev: `${s.oid}^`, path },
    { kind: "rev", rev: s.oid, path },
  ]);
  // The status counts them: read again only when that changes.
  useEffect(() => void core.gitStashes(windowLabel).then(setStashes, () => setStashes([])), [status.stashCount, windowLabel]);
  if (!stashes.length) return null;
  const items = (s: GitStash): MenuEntry[] => [
    { type: "item", icon: ArchiveRestore, key: "apply", label: tr("stashList.apply"), onSelect: () => void run({ kind: "stashApply", index: s.index, pop: false }) },
    { type: "item", icon: PackageOpen, key: "pop", label: tr("stashList.pop_apply_and_drop"), onSelect: () => void run({ kind: "stashApply", index: s.index, pop: true }) },
    { type: "item", icon: GitCompareArrows, key: "cmp", label: tr("stashList.compare"), onSelect: () => void compareStash(s) },
    { type: "separator", key: "s" },
    { type: "item", icon: Trash2, key: "drop", label: tr("stashList.drop"), danger: true, onSelect: () => void run({ kind: "stashDrop", index: s.index }) },
  ];
  return (
    <Section title="Stash" count={stashes.length}>
      {stashes.map((s) => (
        <div
          key={s.oid}
          role="listitem"
          tabIndex={0}
          title={tr("stashList.right_click_apply_pop_compare")}
          onDoubleClick={() => void run({ kind: "stashApply", index: s.index, pop: false })}
          onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, items(s)); }}
          className="flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-7 pr-2.5 text-[12.5px] text-text-muted hover:bg-surface-hover"
        >
          <span className="font-mono text-[11px]">stash@{`{${s.index}}`}</span>
          <span className="min-w-0 truncate">{s.message.replace(/^On [^:]+: /, "")}</span>
        </div>
      ))}
      {menu.element}
      {element}
    </Section>
  );
}
