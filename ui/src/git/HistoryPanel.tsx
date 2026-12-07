import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ArrowRightLeft, Cherry, Copy, ExternalLink, Files, GitBranchPlus, GitCompareArrows, Layers, RefreshCw, Rewind, RotateCcw, Search, Tag, Trash2, X } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { IconButton, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitCommit, type GraphRow } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { useShortcutLabel } from "../workbench/shortcuts";
import { matchShortcut, isMac } from "../workbench/keymap";
import { useWorkbench } from "../workbench/context";
import { CommitDetails } from "./CommitDetails";
import { GraphCell } from "./GraphCell";
import { PullRequestCard } from "./PullRequestCard";
import { repoAbsolute, useCompareFiles } from "./compare";
import { useRunOp } from "./confirmLoss";
import { setHistoryPath, splitPath, useGit } from "./gitStore";
import { forgeName, lanesOf, laneColor, matches, PAGE, relativeDate, reloadLimit, ROW } from "./history";
import { PanelHeading } from "../dock/PanelHeading";
import { tr } from "../lib/i18n.ts";

/** Rows drawn above and below the visible ones. */
const OVERSCAN = 8;
const chip = "inline-flex h-[22px] items-center gap-1 rounded-md border border-border px-2 text-[11px] normal-case tracking-normal whitespace-nowrap";
const refBadge = "inline-flex h-4 max-w-[180px] shrink-0 items-center gap-0.5 truncate rounded-full border px-1.5 text-[9px] font-semibold";

interface Log { commits: GitCommit[]; graph: GraphRow[]; more: boolean }

/** « Historique » (jet-01 Git, right column): the commits of HEAD or of every branch, their graph laid out by the core
 * page by page, refs, `auteur · date · hash`; a filter; one file's history; a click shows the commit's details, the
 * row's menu acts on it; « Pull request » at the bottom. The list is virtual (thousands of commits). */
export function HistoryPanel(props: IDockviewPanelProps) {
  const { api } = props;
  const { windowLabel } = useWorkbench();
  const { info, historyPath, done } = useGit();
  const status = info?.status ?? null;
  const fail = useFail();
  const dialogs = useDialogs();
  const run = useRunOp();
  const menu = useContextMenu();
  const shortcut = useShortcutLabel();
  const { compare, element: compareElement } = useCompareFiles();
  const [all, setAll] = useState(false);
  const [filter, setFilter] = useState("");
  const [filtering, setFiltering] = useState(false);
  const [log, setLog] = useState<Log>({ commits: [], graph: [], more: false });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [web, setWeb] = useState<string | null>(null);
  const [view, setView] = useState({ top: 0, height: 600 });
  const list = useRef<HTMLDivElement>(null);
  // The latest request: an older answer (another query, a page asked before a reload) is dropped.
  const request = useRef(0);
  const loaded = useRef(0);
  loaded.current = log.commits.length;

  const fetchPage = useCallback((skip: number, limit: number) => {
    const id = ++request.current;
    setLoading(true);
    core.gitLog(windowLabel, { all, path: historyPath, skip, limit }).then((page) => {
      if (id !== request.current) return;
      // The history moved since the last page (a fetch from a terminal…): read again from its first commit.
      if (page.stale) return fetchPage(0, reloadLimit(skip + limit));
      setError(null);
      setLoading(false);
      setLog((l) => ({
        commits: skip ? [...l.commits, ...page.commits] : page.commits,
        graph: skip ? [...l.graph, ...page.graph] : page.graph,
        more: page.commits.length === limit,
      }));
    }, (e) => {
      if (id !== request.current) return;
      setLoading(false);
      setError(String(e));
    });
  }, [all, historyPath, windowLabel]);

  const hasRepo = status !== null;
  // From the first commit again when the query changes, the refs move (a commit, a checkout, a push) or a write ends
  // (a fetch moves only remote branches: « Toutes les branches » shows them), as many commits as were shown.
  useEffect(() => {
    if (hasRepo) fetchPage(0, reloadLimit(loaded.current));
  }, [hasRepo, fetchPage, status?.oid, status?.branch, status?.ahead, status?.behind, done]);
  useEffect(() => { if (hasRepo) void core.gitWebUrl(windowLabel).then(setWeb, () => setWeb(null)); }, [hasRepo, status?.upstream, windowLabel]);
  useEffect(() => { list.current?.scrollTo({ top: 0 }); setSelected(null); }, [all, historyPath]);

  const shown = useMemo(() => {
    const q = filter.trim();
    return q ? log.commits.flatMap((c, i) => (matches(c, q) ? [i] : [])) : null;
  }, [filter, log.commits]);
  const count = shown ? shown.length : log.commits.length;
  const lanes = useMemo(() => lanesOf(log.graph), [log.graph]);

  useLayoutEffect(() => {
    const el = list.current;
    if (!el) return;
    const measure = () => setView({ top: el.scrollTop, height: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [hasRepo]);
  // The next page when the end comes near. Not with a filter: one matching nothing would read the whole history
  // (« Chercher dans les commits suivants » at the end of the list).
  const filtered = shown !== null;
  useEffect(() => {
    const end = Math.ceil((view.top + view.height) / ROW) + 40;
    if (!filtered && log.more && !loading && !error && end >= count) fetchPage(log.commits.length, PAGE);
  }, [view, count, filtered, log.more, log.commits.length, loading, error, fetchPage]);

  const indexOf = (n: number) => (shown ? shown[n] : n);
  const commitAt = (n: number) => log.commits[indexOf(n)];
  const selectedCommit = selected ? log.commits.find((c) => c.oid === selected) ?? null : null;
  const headSubject = log.commits.find((c) => c.oid === status?.oid)?.subject ?? "";

  const select = (n: number) => {
    const c = commitAt(n);
    if (!c) return;
    setSelected(c.oid);
    const el = list.current;
    if (el && (n * ROW < el.scrollTop || (n + 1) * ROW > el.scrollTop + el.clientHeight)) el.scrollTop = Math.max(0, n * ROW - el.clientHeight / 2);
  };
  const copyMessage = (c: GitCommit) => void core.gitShow(windowLabel, c.oid).then((d) => copyText(d.body ? `${c.subject}\n\n${d.body}` : c.subject, fail), fail);
  const createBranch = async (c: GitCommit) => {
    const name = await dialogs.prompt({ title: tr("historyPanel.new_branch_on", { value: c.oid.slice(0, 7) }), label: tr("historyPanel.name"), confirmLabel: tr("historyPanel.create") });
    if (name) void run({ kind: "createBranch", name, from: c.oid });
  };
  const compareWorktree = (c: GitCommit) => {
    const root = info?.root ?? "";
    void compare(tr("historyPanel.working_tree", { value: c.oid.slice(0, 7) }), () => core.gitChangedFrom(windowLabel, c.oid), (path) => [
      { kind: "rev", rev: c.oid, path },
      { kind: "worktree", path: repoAbsolute(path, root) },
    ]);
  };
  const rowMenu = (e: React.MouseEvent, n: number) => {
    e.preventDefault();
    e.stopPropagation();
    const c = commitAt(n);
    if (!c) return;
    setSelected(c.oid);
    const merge = c.parents.length > 1;
    const branch = status?.branch ?? "HEAD";
    const reset = (mode: "soft" | "mixed" | "hard", label: string): MenuEntry => ({ type: "item", icon: { soft: Layers, mixed: Files, hard: Trash2 }[mode], key: mode, label, danger: mode === "hard", onSelect: () => void run({ kind: "reset", to: c.oid, mode }) });
    menu.open(e, [
      { type: "item", icon: Copy, key: "hash", label: tr("historyPanel.copy_hash"), shortcut: shortcut("copy"), onSelect: () => void copyText(c.oid, fail) },
      { type: "item", icon: Copy, key: "msg", label: tr("historyPanel.copy_message"), onSelect: () => copyMessage(c) },
      { type: "separator", key: "s1" },
      { type: "item", icon: ArrowRightLeft, key: "checkout", label: tr("historyPanel.checkout_detached_head"), onSelect: () => void run({ kind: "checkout", target: c.oid, create: null }) },
      { type: "item", icon: GitBranchPlus, key: "branch", label: tr("historyPanel.create_a_branch_here"), onSelect: () => void createBranch(c) },
      { type: "item", icon: Cherry, key: "pick", label: merge ? tr("historyPanel.cherry_pick_not_for_a") : "Cherry-pick", disabled: merge, onSelect: () => void run({ kind: "cherryPick", oid: c.oid }) },
      { type: "item", icon: RotateCcw, key: "revert", label: merge ? tr("historyPanel.revert_not_for_a_merge") : "Revert", disabled: merge, onSelect: () => void run({ kind: "revert", oid: c.oid }) },
      {
        type: "submenu", icon: Rewind, key: "reset", label: tr("historyPanel.reset_here", { branch }),
        items: [
          reset("soft", tr("historyPanel.soft_keeps_the_index_and")),
          reset("mixed", tr("historyPanel.mixed_keeps_the_files")),
          reset("hard", tr("historyPanel.hard_discards_changes")),
        ],
      },
      { type: "separator", key: "s2" },
      { type: "item", icon: GitCompareArrows, key: "cmp", label: tr("historyPanel.compare_with_the_working_tree"), onSelect: () => compareWorktree(c) },
      { type: "item", icon: ExternalLink, key: "web", label: tr("historyPanel.open_on", { value: web ? forgeName(web) : "GitHub" }), disabled: !web, onSelect: () => web && void openUrl(`${web}/commit/${c.oid}`).catch(fail) },
    ]);
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    const n = selectedCommit ? (shown ? shown.indexOf(log.commits.indexOf(selectedCommit)) : log.commits.indexOf(selectedCommit)) : -1;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      select(Math.min(count - 1, Math.max(0, n + (e.key === "ArrowDown" ? 1 : -1))));
    } else if (e.key === "Escape") setSelected(null);
    else if (selectedCommit && matchShortcut(e, isMac, "editor") === "copy") {
      e.preventDefault();
      void copyText(selectedCommit.oid, fail);
    }
  };

  const first = Math.max(0, Math.floor(view.top / ROW) - OVERSCAN);
  const last = Math.min(count, Math.ceil((view.top + view.height) / ROW) + OVERSCAN);
  const rows = [];
  for (let n = first; n < last; n++) {
    const i = indexOf(n);
    const c = log.commits[i];
    const row = log.graph[i];
    const head = c.oid === status?.oid;
    const refs = c.refs;
    rows.push(
      <div
        key={c.oid}
        role="option"
        aria-selected={selected === c.oid}
        onClick={() => setSelected(selected === c.oid ? null : c.oid)}
        onContextMenu={(e) => rowMenu(e, n)}
        style={{ top: n * ROW, height: ROW }}
        className={`absolute inset-x-1.5 flex cursor-default gap-1.5 overflow-hidden rounded-md px-2 py-1.5 ${selected === c.oid ? "bg-accent-muted" : "hover:bg-surface-hover"}`}
      >
        {/* With a filter the rows are not adjacent: no lines, the dot only. */}
        {shown ? <GraphCell row={{ ...row, lane: 0, edges: [] }} next={undefined} lanes={1} head={head} /> : <GraphCell row={row} next={log.graph[i + 1]} lanes={lanes} head={head} />}
        <div className="flex min-w-0 flex-1 flex-col gap-[3px]">
          <span className="truncate text-[12.5px] leading-4" title={c.subject}>{c.subject}</span>
          <span className="flex min-w-0 items-center gap-1.5 overflow-hidden whitespace-nowrap text-[11px] leading-4 text-text-muted">
            {refs.map((r) => (
              r.kind === "head"
                ? <span key={`h${r.name}`} title={r.name === "HEAD" ? tr("historyPanel.detached_head") : `HEAD → ${r.name}`} className={`${refBadge} border-[color-mix(in_srgb,var(--color-accent)_45%,transparent)] bg-accent-muted text-accent`}>HEAD</span>
                : <span key={`${r.kind}${r.name}`} title={r.name} className={`${refBadge} border-border`} style={r.kind === "branch" ? { color: laneColor(row.color) } : undefined}>
                    {r.kind === "tag" && <Tag size={9} strokeWidth={2} className="shrink-0" />}{r.name}
                  </span>
            ))}
            {refs.length > 0
              ? <span className="shrink-0">{relativeDate(c.time, Date.now() / 1000)}</span>
              : <span className="truncate">{c.author} · {relativeDate(c.time, Date.now() / 1000)} · <span className="font-mono">{c.oid.slice(0, 7)}</span></span>}
          </span>
        </div>
      </div>,
    );
  }

  const [fileName] = historyPath ? splitPath(historyPath) : [""];
  let body: React.ReactNode;
  if (!info?.ready) body = <p className="px-3.5 py-2 text-xs text-text-muted">{tr("historyPanel.loading")}</p>;
  else if (!status) body = <p className="px-3.5 py-2 text-xs text-text-muted">{tr("historyPanel.this_project_is_not_in")}</p>;
  else {
    body = (
      <>
        {(filtering || filter) && (
          <div className="flex shrink-0 items-center gap-1.5 px-2.5 pb-1.5">
            <input
              autoFocus
              aria-label={tr("historyPanel.filter_history")}
              placeholder={tr("historyPanel.subject_author_or_hash")}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Escape") { setFilter(""); setFiltering(false); } }}
              className="h-7 min-w-0 flex-1 rounded-md border border-border bg-surface-raised px-2 text-[12px] outline-none focus:border-accent"
            />
          </div>
        )}
        {historyPath && (
          <div className="flex shrink-0 items-center gap-1.5 px-3.5 pb-1.5 text-[11.5px] text-text-muted">
            <span className="min-w-0 truncate" title={historyPath}>{tr("historyPanel.history_of")}{" "}<span className="text-text">{fileName}</span></span>
            <Tooltip label={tr("historyPanel.whole_history")}>
              <button type="button" aria-label={tr("historyPanel.whole_history")} onClick={() => setHistoryPath(null)} className="rounded p-0.5 hover:bg-surface-hover hover:text-text"><X size={12} strokeWidth={1.75} /></button>
            </Tooltip>
          </div>
        )}
        <div
          ref={list}
          role="listbox"
          aria-label="Commits"
          tabIndex={0}
          onKeyDown={onKeyDown}
          onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
          className="relative min-h-0 flex-1 overflow-y-auto outline-none"
        >
          <div style={{ height: count * ROW }}>{rows}</div>
          {shown && log.more && (
            <button type="button" disabled={loading} onClick={() => fetchPage(log.commits.length, PAGE)} className="mx-3.5 my-2 text-[12px] text-text-muted hover:text-text disabled:opacity-50">
              {loading ? tr("historyPanel.reading") : tr("historyPanel.search_the_next_commits_read", { PAGE, length: log.commits.length })}
            </button>
          )}
          {error && <p className="selectable absolute inset-x-3.5 top-2 whitespace-pre-wrap text-[12px] text-danger">{error}</p>}
          {!error && !loading && count === 0 && <p className="absolute inset-x-3.5 top-2 text-[12px] text-text-muted">{filter ? tr("historyPanel.no_matching_commit") : tr("historyPanel.no_commit")}</p>}
        </div>
        {selectedCommit && <CommitDetails commit={selectedCommit} onClose={() => setSelected(null)} />}
        <PullRequestCard headSubject={headSubject} />
      </>
    );
  }

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">{tr("historyPanel.history")}</span>
        {status && (
          <>
            <Tooltip label={tr("historyPanel.filter_subject_author_hash")} side="bottom">
              <IconButton aria-label={tr("historyPanel.filter_history")} aria-pressed={filtering} size="sm" variant="ghost" onClick={() => { setFiltering(!filtering); if (filtering) setFilter(""); }}><Search size={14} strokeWidth={1.75} /></IconButton>
            </Tooltip>
            <Tooltip label={tr("historyPanel.refresh")} side="bottom">
              <IconButton aria-label={tr("historyPanel.refresh_history")} size="sm" variant="ghost" onClick={() => fetchPage(0, reloadLimit(loaded.current))}><RefreshCw size={14} strokeWidth={1.75} /></IconButton>
            </Tooltip>
            <Tooltip label={all ? tr("historyPanel.show_head_only") : tr("historyPanel.show_all_branches_remotes_and")} side="bottom">
              <button type="button" aria-pressed={all} onClick={() => setAll(!all)} className={`${chip} ${all ? "bg-accent-muted text-accent" : "bg-surface-raised hover:text-text"}`}>{tr("historyPanel.all_branches")}</button>
            </Tooltip>
          </>
        )}
        <Tooltip label={tr("historyPanel.close_history")} shortcut={shortcut("gitHistory")} side="bottom">
          <IconButton aria-label={tr("historyPanel.close_history")} size="sm" variant="ghost" onClick={() => api.close()}><X size={14} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </PanelHeading>
      {body}
      {menu.element}
      {compareElement}
    </div>
  );
}
