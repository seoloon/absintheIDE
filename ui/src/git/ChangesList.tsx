import { useState, type ReactNode } from "react";
import { Check, ChevronDown, Copy, EyeOff, FileDiff, FileText, FolderOpen, GitCompareArrows, ListTree, Minus, Plus, Trash2, Undo2 } from "lucide-react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, revealLabel } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { joinPath, withRootSeparator } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { confirmMarkers, useRunOp } from "./confirmLoss";
import { findConflicts } from "./conflicts";
import { useOpenDiff } from "./compare";
import type { DiffSide } from "./diffSides";
import { changeColor, changeLetter, groups, splitPath, type GitEntry, type GitStatus } from "./gitStore";
import { tr } from "../lib/i18n.ts";

type List = "conflicts" | "staged" | "unstaged" | "untracked";

const header = "flex h-[var(--absinthe-row)] items-center gap-1.5 rounded-[6px] pl-2 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted";

/** A list's title (jet-01: chevron, name, count, an action on the right), folding it. */
export function Section({ title, count, action, children }: { title: string; count: number; action?: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(true);
  return (
    <div className="mt-1.5 first:mt-0">
      <div className={header}>
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex min-w-0 items-center gap-1.5 uppercase hover:text-text">
          <ChevronDown size={14} strokeWidth={1.75} className={`shrink-0 transition-transform ${open ? "" : "-rotate-90"}`} />
          {title}
          <span className="flex h-4 items-center rounded-full border border-border px-1.5 text-[10px] font-semibold">{count}</span>
        </button>
        <span className="flex-1" />
        {action}
      </div>
      {open && children}
    </div>
  );
}

const link = "normal-case tracking-normal hover:text-text";

/** « Conflits », « Indexés » (« Tout retirer »), « Modifiés » and « Non suivis » (« Tout indexer »): language icon, name,
 * folder greyed, coloured letter; each row's menu (conception §2.5, jet-01). */
export function ChangesList({ status, root }: { status: GitStatus; root: string }) {
  const { windowLabel, workspace, openFile, revealFile } = useWorkbench();
  const run = useRunOp();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [selected, setSelected] = useState<string | null>(null);
  const g = groups(status.entries);
  const abs = (path: string) => joinPath(root, withRootSeparator(path, root));
  const paths = (list: GitEntry[]) => list.map((e) => e.path);
  const openDiff = useOpenDiff();
  // « Indexés »: HEAD ↔ index; a conflict: ours ↔ theirs; the others: index ↔ working copy (editable).
  const diff = (entry: GitEntry, list: List) => {
    const rev = (r: string): DiffSide => ({ kind: "rev", rev: r, path: entry.path });
    // A staged rename: HEAD's side under its old name.
    if (list === "staged") return openDiff({ kind: "rev", rev: "HEAD", path: entry.origPath ?? entry.path }, rev("INDEX"));
    if (list === "conflicts") return openDiff(rev(":2"), rev(":3"));
    openDiff(rev("INDEX"), entry.worktree === "deleted" ? { kind: "text", label: tr("changesList.deleted"), text: "" } : { kind: "worktree", path: abs(entry.path) });
  };
  // Double-click and Entrée: the diff; a conflict opens its file, where it is resolved.
  const activate = (entry: GitEntry, list: List) => (list === "conflicts" ? openFile(abs(entry.path)) : diff(entry, list));

  const discardUntracked = async (list: string[]) => {
    const title = list.length === 1 ? tr("changesList.move_to_the_trash", { value: list[0] }) : tr("changesList.move_untracked_files_to_the", { length: list.length });
    const ok = await dialogs.confirm({ title, body: tr("changesList.this_file_is_not_tracked"), confirmLabel: tr("changesList.move_to_trash") });
    if (ok === true) await core.gitDiscardUntracked(windowLabel, list).catch(fail);
  };

  // As the editor's banner: refused while the file on disk still has markers, unless « Marquer quand même ».
  const markResolved = async (entry: GitEntry) => {
    const text = await core.fileTextAt(windowLabel, abs(entry.path)).then((t) => t.text, () => null);
    if (!(await confirmMarkers(dialogs, text === null ? null : findConflicts(text).length))) return;
    void run({ kind: "markResolved", paths: [entry.path] });
  };

  const rowMenu = (e: React.MouseEvent, entry: GitEntry, list: List) => {
    e.preventDefault();
    e.stopPropagation();
    setSelected(`${list}:${entry.path}`);
    const items: MenuEntry[] = [];
    if (list === "staged") items.push({ type: "item", icon: Minus, key: "unstage", label: tr("changesList.unstage"), onSelect: () => void run({ kind: "unstage", paths: [entry.path] }) });
    else if (list === "conflicts") items.push({ type: "item", icon: Check, key: "stage", label: tr("changesList.mark_as_resolved"), onSelect: () => void markResolved(entry) });
    else items.push({ type: "item", icon: Plus, key: "stage", label: tr("changesList.stage"), onSelect: () => void run({ kind: "stage", paths: [entry.path] }) });
    if (list === "unstaged") items.push({ type: "item", icon: Undo2, key: "discard", label: tr("changesList.discard_changes"), danger: true, onSelect: () => void run({ kind: "discard", paths: [entry.path] }) });
    if (list === "untracked") items.push({ type: "item", icon: Trash2, key: "trash", label: tr("changesList.move_to_trash"), danger: true, onSelect: () => void discardUntracked([entry.path]) });
    items.push(
      { type: "separator", key: "s" },
      { type: "item", icon: list === "conflicts" ? GitCompareArrows : FileDiff, key: "diff", label: list === "conflicts" ? tr("changesList.compare_versions") : tr("changesList.open_diff"), onSelect: () => diff(entry, list) },
      { type: "item", icon: FileText, key: "open", label: tr("changesList.open"), disabled: entry.worktree === "deleted", onSelect: () => openFile(abs(entry.path)) },
      { type: "item", icon: Copy, key: "copy", label: tr("changesList.copy_path"), onSelect: () => void copyText(abs(entry.path), fail) },
      { type: "item", icon: ListTree, key: "reveal", label: tr("changesList.reveal_in_file_manager"), disabled: entry.worktree === "deleted", onSelect: () => revealFile(abs(entry.path)) },
      { type: "item", icon: FolderOpen, key: "os", label: revealLabel, disabled: entry.worktree === "deleted", onSelect: () => void core.revealPath(workspace.id, abs(entry.path)).catch(fail) },
    );
    if (list === "untracked") items.push({ type: "item", icon: EyeOff, key: "ignore", label: tr("changesList.add_to_gitignore"), onSelect: () => void core.gitIgnore(windowLabel, entry.path).catch(fail) });
    menu.open(e, items);
  };

  const row = (entry: GitEntry, list: List) => {
    const [name, dir] = splitPath(entry.path);
    const type = fileType(name);
    const change = list === "conflicts" ? "conflict" : list === "staged" ? entry.index : entry.worktree;
    const key = `${list}:${entry.path}`;
    return (
      <div
        key={key}
        role="listitem"
        tabIndex={0}
        title={entry.origPath ? `${entry.origPath} → ${entry.path}` : entry.path}
        onClick={() => setSelected(key)}
        onDoubleClick={() => activate(entry, list)}
        onKeyDown={(e) => { if (e.key === "Enter") activate(entry, list); }}
        onContextMenu={(e) => rowMenu(e, entry, list)}
        className={`flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-7 pr-2.5 text-[12.5px] ${selected === key ? "bg-accent-muted" : "hover:bg-surface-hover"}`}
      >
        <span className="w-3.5 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color ?? "var(--color-text-muted)" }}>{type?.label ?? "·"}</span>
        <span className={`shrink-0 ${entry.worktree === "deleted" || entry.index === "deleted" ? "line-through" : ""}`}>{name}</span>
        <span className="min-w-0 truncate text-[11px] text-text-muted">{dir}</span>
        <span className="flex-1" />
        <span className="shrink-0 font-mono text-[11px]" style={{ color: changeColor(change) }}>{change === "conflict" ? "!" : changeLetter(change)}</span>
      </div>
    );
  };

  return (
    <div role="list" aria-label={tr("changesList.changes")}>
      {g.conflicts.length > 0 && (
        <Section title={tr("changesList.conflicts")} count={g.conflicts.length}>{g.conflicts.map((e) => row(e, "conflicts"))}</Section>
      )}
      <Section title={tr("changesList.staged")} count={g.staged.length} action={g.staged.length > 0 && <button type="button" className={link} onClick={() => void run({ kind: "unstageAll" })}>{tr("changesList.unstage_all")}</button>}>
        {g.staged.map((e) => row(e, "staged"))}
      </Section>
      <Section title={tr("changesList.modified")} count={g.unstaged.length} action={g.unstaged.length > 0 && <button type="button" className={link} onClick={() => void run({ kind: "stage", paths: paths(g.unstaged) })}>{tr("changesList.stage_all")}</button>}>
        {g.unstaged.map((e) => row(e, "unstaged"))}
      </Section>
      {g.untracked.length > 0 && (
        <Section title={tr("changesList.untracked")} count={g.untracked.length} action={<button type="button" className={link} onClick={() => void run({ kind: "stage", paths: paths(g.untracked) })}>{tr("changesList.stage_all")}</button>}>
          {g.untracked.map((e) => row(e, "untracked"))}
        </Section>
      )}
      {status.truncated && <p className="px-2 py-1 text-[11px] text-accent-2">{tr("changesList.more_than_10_000_changes")}</p>}
      {menu.element}
    </div>
  );
}
