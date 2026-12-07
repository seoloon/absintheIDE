import { useEffect, useState } from "react";
import { Copy, FileDiff, FileText, GitCompareArrows, History, ListTree, X } from "lucide-react";
import { IconButton, useContextMenu } from "@coresys/cscl-ui";
import { core, type GitCommit } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { isMac, matchShortcut } from "../workbench/keymap";
import { useShortcutLabel } from "../workbench/shortcuts";
import { repoAbsolute, useOpenDiff } from "./compare";
import { setHistoryPath, splitPath, useGit } from "./gitStore";
import { tr, language } from "../lib/i18n.ts";

type Detail = Awaited<ReturnType<typeof core.gitShow>>;

/** A commit of « Historique »: its message, author and date, and its files with `+a −b` (a merge: against its first
 * parent); a click on a file opens its diff `commit^ ↔ commit`. */
export function CommitDetails({ commit, onClose }: { commit: GitCommit; onClose: () => void }) {
  const { windowLabel, openFile, revealFile } = useWorkbench();
  const root = useGit().info?.root ?? "";
  const openDiff = useOpenDiff();
  const menu = useContextMenu();
  const fail = useFail();
  const shortcut = useShortcutLabel();
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    setDetail(null);
    setError(null);
    core.gitShow(windowLabel, commit.oid).then((d) => alive && setDetail(d), (e) => alive && setError(String(e)));
    return () => { alive = false; };
  }, [commit.oid, windowLabel]);
  // The left side of a root commit's diff is empty (the core answers « absent » for `<root>^`).
  const diff = (f: Detail["files"][number]) => openDiff({ kind: "rev", rev: `${commit.oid}^`, path: f.origPath ?? f.path }, { kind: "rev", rev: commit.oid, path: f.path });
  const fileMenu = (e: React.MouseEvent, f: Detail["files"][number]) => {
    e.preventDefault();
    e.stopPropagation();
    const abs = repoAbsolute(f.path, root);
    menu.open(e, [
      { type: "item", icon: FileDiff, key: "diff", label: tr("commitDetails.open_diff"), shortcut: tr("keys.enter"), onSelect: () => diff(f) },
      { type: "item", icon: FileText, key: "open", label: tr("commitDetails.open_file"), onSelect: () => openFile(abs) },
      { type: "item", icon: GitCompareArrows, key: "cmp", label: tr("commitDetails.compare_with_the_working_tree"), onSelect: () => openDiff({ kind: "rev", rev: commit.oid, path: f.path }, { kind: "worktree", path: abs }) },
      { type: "item", icon: History, key: "history", label: tr("commitDetails.file_history"), onSelect: () => setHistoryPath(f.path) },
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "copy", label: tr("commitDetails.copy_path"), shortcut: shortcut("copy"), onSelect: () => void copyText(f.path, fail) },
      { type: "item", icon: ListTree, key: "reveal", label: tr("commitDetails.reveal_in_file_manager"), onSelect: () => revealFile(abs) },
    ]);
  };
  const date = new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(new Date(commit.time * 1000));

  return (
    <div className="flex max-h-[50%] min-h-0 shrink-0 flex-col border-t border-border">
      <div className="flex items-start gap-2 px-3.5 pt-2.5">
        <div className="min-w-0 flex-1">
          <p className="selectable text-[12.5px] font-medium">{commit.subject}</p>
          <p className="selectable mt-0.5 text-[11px] text-text-muted">
            {commit.author} &lt;{commit.email}&gt; · {date} · <span className="font-mono">{commit.oid.slice(0, 10)}</span>
            {commit.parents.length > 1 && tr("commitDetails.merge_compared_with_the_first")}
          </p>
        </div>
        <Tooltip label={tr("commitDetails.close_details")} side="bottom">
          <IconButton aria-label={tr("commitDetails.close_details")} size="sm" variant="ghost" onClick={onClose}><X size={14} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-1.5 pb-2">
        {detail?.body && <p className="selectable whitespace-pre-wrap break-words px-2 pt-2 text-[12px] text-text-muted">{detail.body}</p>}
        {error && <p className="selectable px-2 pt-2 text-[12px] text-danger">{error}</p>}
        {!detail && !error && <p className="px-2 pt-2 text-[12px] text-text-muted">{tr("commitDetails.loading")}</p>}
        {detail && (
          <div role="list" aria-label={tr("commitDetails.commit_files")} className="pt-1.5">
            {detail.files.length === 0 && <p className="px-2 text-[12px] text-text-muted">{tr("commitDetails.no_file_changed")}</p>}
            {detail.files.map((f) => {
              const [name, dir] = splitPath(f.path);
              const type = fileType(name);
              return (
                <button
                  key={f.path}
                  type="button"
                  role="listitem"
                  title={f.origPath ? `${f.origPath} → ${f.path}` : tr("commitDetails.open_diff_2", { path: f.path })}
                  onClick={() => diff(f)}
                  onContextMenu={(e) => fileMenu(e, f)}
                  onKeyDown={(e) => { if (matchShortcut(e, isMac, "editor") === "copy") { e.preventDefault(); void copyText(f.path, fail); } }}
                  className="flex h-[var(--absinthe-row)] w-full items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-2 pr-2.5 text-left text-[12.5px] hover:bg-surface-hover"
                >
                  <span className="w-3.5 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color ?? "var(--color-text-muted)" }}>{type?.label ?? "·"}</span>
                  <span className="shrink-0">{name}</span>
                  <span className="min-w-0 truncate text-[11px] text-text-muted">{dir}</span>
                  <span className="flex-1" />
                  {f.binary
                    ? <span className="shrink-0 text-[11px] text-text-muted">{tr("commitDetails.binary")}</span>
                    : <span className="shrink-0 font-mono text-[11px]"><span className="text-accent">+{f.added}</span> <span className="text-danger">−{f.removed}</span></span>}
                </button>
              );
            })}
          </div>
        )}
      </div>
      {menu.element}
    </div>
  );
}
