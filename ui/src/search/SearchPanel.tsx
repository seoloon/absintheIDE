import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ChevronDown, ChevronsDownUp, Copy, FileMinus, FileText, FolderMinus, LoaderCircle, RefreshCw, Replace, ReplaceAll } from "lucide-react";
import { IconButton, Switch, useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { copyText, useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { baseName, parentPath, pathToUri, relativePath } from "../lib/paths";
import { Tooltip } from "../lib/Tooltip";
import { offsetOf } from "../lsp/diagnostics";
import { viewFor } from "../lsp/workspace";
import { useWorkbench } from "../workbench/context";
import { isMac, matchShortcut, type ShortcutId } from "../workbench/keymap";
import { useShortcutLabel } from "../workbench/shortcuts";
import { ReplacePreview } from "./ReplacePreview";
import { patchSearch, rowsOf, runSearch, setSearch, snippetStart, stopSearch, summaryText, useSearch, type FileMatches, type LineMatch, type SearchState } from "./searchStore";
import { PanelHeading } from "../dock/PanelHeading";
import { tr } from "../lib/i18n.ts";

const field = "flex h-[30px] min-w-0 items-center gap-0.5 rounded-md border border-border bg-surface-raised pl-2.5 pr-1 focus-within:border-accent";
const input = "min-w-0 flex-1 bg-transparent text-[12.5px] text-text outline-none placeholder:text-text-muted";
const row = "absolute inset-x-1.5 flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pr-2.5 text-[12.5px] hover:bg-surface-hover focus:bg-accent-muted focus:outline-none";
// Rows past the visible ones rendered on each side (the list is virtual: 10,000 results froze the window for ~12 s).
const OVERSCAN = 10;
const PAD = 8;

type Option = "caseSensitive" | "wholeWord" | "regex";
const OPTIONS: { key: Option; label: string; text: string; shortcut: ShortcutId }[] = [
  { key: "caseSensitive", label: tr("searchPanel.match_case"), text: "Aa", shortcut: "searchCase" },
  { key: "wholeWord", label: tr("searchPanel.whole_word"), text: "ab|", shortcut: "searchWord" },
  { key: "regex", label: tr("searchPanel.regular_expression"), text: ".*", shortcut: "searchRegex" },
];
const OPTION_OF: Partial<Record<ShortcutId, Option>> = { searchCase: "caseSensitive", searchWord: "wholeWord", searchRegex: "regex" };

/** The line's text with its matches marked, from `snippetStart`. */
function Highlighted({ m }: { m: LineMatch }) {
  const from = snippetStart(m.text, m.ranges[0]?.[0] ?? 0);
  const parts: ReactNode[] = [from > 0 && !/^\s*$/.test(m.text.slice(0, from)) ? "…" : ""];
  let at = from;
  for (const [s, e] of m.ranges) {
    const [start, end] = [Math.max(s, at), Math.min(e, m.text.length)];
    if (end <= start) continue;
    parts.push(m.text.slice(at, start), <mark key={start} className="rounded-[3px] bg-accent-muted text-accent">{m.text.slice(start, end)}</mark>);
    at = end;
  }
  parts.push(m.text.slice(at));
  return <span className="min-w-0 truncate">{parts}</span>;
}

/** « Rechercher » (side panel, `Ctrl+Maj+F`, the Git panel's look): the pattern and its options, « Remplacer »
 * (folding), include / exclude globs, ignored files; results by file, each line with its matches marked, a click
 * opens the file there; « Remplacer tout » shows the preview first. */
export function SearchPanel(props: IDockviewPanelProps) {
  const { workspace, openFile } = useWorkbench();
  const s = useSearch();
  const label = useShortcutLabel();
  const menu = useContextMenu();
  const fail = useFail();
  const patternRef = useRef<HTMLInputElement>(null);
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const [preview, setPreview] = useState<FileMatches[] | null>(null);
  const r = s.results;
  const running = !r.done;

  useEffect(() => { patternRef.current?.focus(); patternRef.current?.select(); }, [s.focus]);

  const rel = (path: string) => relativePath(path, workspace.root).replace(/\\/g, "/");
  const exclude = (glob: string) => setSearch({ exclude: [...s.exclude.split(",").map((g) => g.trim()).filter(Boolean), glob].join(", ") });
  const toggle = (o: Option) => setSearch({ [o]: !s[o] } as Partial<SearchState>);
  // Alt+C / Alt+W / Alt+R in the fields; Entrée searches at once.
  const onKeyDown = (e: React.KeyboardEvent) => {
    const id = matchShortcut(e.nativeEvent, isMac, "editor");
    const option = id ? OPTION_OF[id] : undefined;
    if (option) { e.preventDefault(); toggle(option); }
    else if (e.key === "Enter") { e.preventDefault(); void runSearch(); }
  };

  const go = async (path: string, m: LineMatch) => {
    openFile(path);
    const view = await viewFor(pathToUri(path), 10_000);
    if (!view) return;
    const [start, end] = m.ranges[0] ?? [0, 0];
    view.focus();
    view.dispatch({ selection: { anchor: offsetOf(view.state.doc, { line: m.line, character: start }), head: offsetOf(view.state.doc, { line: m.line, character: end }) }, scrollIntoView: true });
  };

  const fileItems = (f: FileMatches): MenuEntry[] => {
    const dir = parentPath(rel(f.path));
    return [
      { type: "item", icon: Copy, key: "path", label: tr("searchPanel.copy_path"), onSelect: () => void copyText(f.path, fail) },
      { type: "separator", key: "s1" },
      { type: "item", icon: FileMinus, key: "exFile", label: tr("searchPanel.exclude_this_file"), onSelect: () => exclude(rel(f.path)) },
      { type: "item", icon: FolderMinus, key: "exDir", label: tr("searchPanel.exclude_this_folder"), disabled: dir === rel(f.path), onSelect: () => exclude(`${dir}/`) },
      { type: "separator", key: "s2" },
      { type: "item", icon: Replace, key: "replace", label: tr("searchPanel.replace_in_this_file"), onSelect: () => setPreview([f]) },
    ];
  };
  const onFileMenu = (e: React.MouseEvent, f: FileMatches) => {
    e.preventDefault();
    e.stopPropagation();
    menu.open(e, [{ type: "item", icon: FileText, key: "open", label: tr("searchPanel.open"), onSelect: () => openFile(f.path) }, ...fileItems(f)]);
  };
  const onLineMenu = (e: React.MouseEvent, f: FileMatches, m: LineMatch) => {
    e.preventDefault();
    e.stopPropagation();
    menu.open(e, [
      { type: "item", icon: FileText, key: "open", label: tr("searchPanel.open"), onSelect: () => void go(f.path, m) },
      { type: "item", icon: Copy, key: "line", label: tr("searchPanel.copy_line"), onSelect: () => void copyText(m.text, fail) },
      ...fileItems(f),
    ]);
  };

  const allFolded = r.files.length > 0 && r.files.every((f) => folded.has(f.path));

  // The virtual list: only the rows in view are in the DOM (row height: --absinthe-row).
  const list = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 0 });
  const [rowHeight, setRowHeight] = useState(26);
  const rows = useMemo(() => rowsOf(r.files, folded), [r.files, folded]);
  const pendingFocus = useRef<number | null>(null);
  useLayoutEffect(() => {
    const el = list.current;
    if (!el) return;
    const measure = () => {
      setView({ top: el.scrollTop, height: el.clientHeight });
      setRowHeight(parseFloat(getComputedStyle(el).getPropertyValue("--absinthe-row")) || 26);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => { list.current?.scrollTo({ top: 0 }); }, [r.id]);
  // A row reached with the arrows may not be in the DOM yet: focused once rendered.
  useEffect(() => {
    const n = pendingFocus.current;
    if (n === null) return;
    const el = list.current?.querySelector<HTMLElement>(`[data-row="${n}"]`);
    if (el) { pendingFocus.current = null; el.focus({ preventScroll: true }); }
  });
  const toggleFold = (path: string, open: boolean) => setFolded((x) => { const y = new Set(x); if (open) y.add(path); else y.delete(path); return y; });
  // ↑ / ↓ move through every row (Tab only reaches the ones in the DOM); Entrée opens, a click on a file folds it.
  const onListKey = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const at = Number((document.activeElement as HTMLElement | null)?.dataset.row ?? -1);
    const n = Math.min(rows.length - 1, Math.max(0, at + (e.key === "ArrowDown" ? 1 : -1)));
    const el = list.current;
    if (!el || !rows.length) return;
    e.preventDefault();
    const y = PAD + n * rowHeight;
    if (y < el.scrollTop || y + rowHeight > el.scrollTop + el.clientHeight) el.scrollTop = Math.max(0, y - el.clientHeight / 2);
    pendingFocus.current = n;
    const target = el.querySelector<HTMLElement>(`[data-row="${n}"]`);
    if (target) { pendingFocus.current = null; target.focus({ preventScroll: true }); }
  };
  const first = Math.max(0, Math.floor((view.top - PAD) / rowHeight) - OVERSCAN);
  const last = Math.min(rows.length, Math.ceil((view.top + view.height) / rowHeight) + OVERSCAN);
  const rendered: ReactNode[] = [];
  for (let n = first; n < last; n++) {
    const { file: f, match: m } = rows[n];
    const style = { top: PAD + n * rowHeight };
    if (m) {
      rendered.push(
        <div key={`${f.path}:${m.line}`} data-row={n} style={style} role="listitem" tabIndex={0} title={tr("searchPanel.line", { value: m.line + 1 })}
          onClick={() => void go(f.path, m)}
          onKeyDown={(e) => { if (e.key === "Enter") void go(f.path, m); }}
          onContextMenu={(e) => onLineMenu(e, f, m)}
          className={`${row} pl-7`}>
          <span className="w-7 shrink-0 text-right font-mono text-[11px] text-text-muted">{m.line + 1}</span>
          <Highlighted m={m} />
        </div>,
      );
      continue;
    }
    const name = baseName(f.path);
    const dir = parentPath(rel(f.path));
    const type = fileType(name);
    const open = !folded.has(f.path);
    const count = f.matches.reduce((k, x) => k + x.ranges.length, 0);
    rendered.push(
      <div key={f.path} data-row={n} style={style} role="listitem" tabIndex={0} title={rel(f.path)} aria-expanded={open}
        onClick={() => toggleFold(f.path, open)}
        onKeyDown={(e) => { if (e.key === "Enter") openFile(f.path); }}
        onContextMenu={(e) => onFileMenu(e, f)}
        className={`${row} pl-1`}>
        <ChevronDown size={14} strokeWidth={1.75} className={`shrink-0 text-text-muted transition-transform ${open ? "" : "-rotate-90"}`} />
        <span className="w-3.5 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color ?? "var(--color-text-muted)" }}>{type?.label ?? "·"}</span>
        <span className="shrink-0">{name}</span>
        <span className="min-w-0 truncate text-[11px] text-text-muted">{dir === rel(f.path) ? "" : dir}</span>
        <span className="flex-1" />
        <span className="flex h-4 shrink-0 items-center rounded-full border border-border px-1.5 text-[10px] font-semibold text-text-muted">{count}</span>
      </div>,
    );
  }
  const status = s.error ? null : running ? tr("searchPanel.searching") : s.pattern ? summaryText(r) : null;

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">{tr("searchPanel.search")}</span>
        {running && (
          <Tooltip label={tr("searchPanel.stop_search")} side="bottom">
            <button type="button" onClick={stopSearch} className="flex h-6 items-center gap-1 rounded-md px-1.5 normal-case tracking-normal text-text-muted hover:bg-surface-hover hover:text-text">
              <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />{tr("searchPanel.stop")}
            </button>
          </Tooltip>
        )}
        <Tooltip label={allFolded ? tr("searchPanel.expand_all") : tr("searchPanel.collapse_all")} side="bottom">
          <IconButton aria-label={allFolded ? tr("searchPanel.expand_all") : tr("searchPanel.collapse_all")} size="sm" variant="ghost" disabled={!r.files.length} onClick={() => setFolded(allFolded ? new Set() : new Set(r.files.map((f) => f.path)))}>
            <ChevronsDownUp size={14} strokeWidth={1.75} />
          </IconButton>
        </Tooltip>
        <Tooltip label={tr("searchPanel.refresh")} side="bottom">
          <IconButton aria-label={tr("searchPanel.refresh")} size="sm" variant="ghost" onClick={() => void runSearch()}><RefreshCw size={14} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </PanelHeading>
      <div className="flex flex-col gap-1.5 px-3 pb-2" onKeyDown={onKeyDown}>
        <div className="flex gap-1">
          <Tooltip label={s.showReplace ? tr("searchPanel.hide_replace") : tr("searchPanel.replace")} side="bottom">
            <button type="button" aria-expanded={s.showReplace} aria-label={tr("searchPanel.replace")} onClick={() => patchSearch({ showReplace: !s.showReplace })} className="flex h-[30px] w-5 shrink-0 items-center justify-center rounded-md text-text-muted hover:bg-surface-hover hover:text-text">
              <ChevronDown size={14} strokeWidth={1.75} className={`transition-transform ${s.showReplace ? "" : "-rotate-90"}`} />
            </button>
          </Tooltip>
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <div className={field}>
              <input ref={patternRef} aria-label={tr("searchPanel.search")} placeholder={tr("searchPanel.search")} spellCheck={false} value={s.pattern} onChange={(e) => setSearch({ pattern: e.target.value })} className={input} />
              {OPTIONS.map((o) => (
                <Tooltip key={o.key} label={o.label} shortcut={label(o.shortcut)} side="bottom">
                  <button type="button" aria-label={o.label} aria-pressed={s[o.key]} onClick={() => toggle(o.key)}
                    className={`flex h-[22px] min-w-[22px] shrink-0 items-center justify-center rounded-[6px] px-1 font-mono text-[11px] ${s[o.key] ? "bg-accent-muted text-accent" : "text-text-muted hover:bg-surface-hover hover:text-text"}`}>
                    {o.text}
                  </button>
                </Tooltip>
              ))}
            </div>
            {s.showReplace && (
              <div className={field}>
                <input aria-label={tr("searchPanel.replace_with")} placeholder={s.regex ? tr("searchPanel.replace_1_first_group") : tr("searchPanel.replace")} spellCheck={false} value={s.replace} onChange={(e) => patchSearch({ replace: e.target.value })} className={input} />
                <Tooltip label={tr("searchPanel.replace_all_preview_first")} side="bottom">
                  <button type="button" aria-label={tr("searchPanel.replace_all")} disabled={running || !r.files.length} onClick={() => setPreview(r.files)} className="flex h-[22px] w-[22px] shrink-0 items-center justify-center rounded-[6px] text-text-muted hover:bg-surface-hover hover:text-text disabled:opacity-40">
                    <ReplaceAll size={14} strokeWidth={1.75} />
                  </button>
                </Tooltip>
              </div>
            )}
          </div>
        </div>
        <div className={`${field} ml-6`}>
          <input aria-label={tr("searchPanel.files_to_include")} placeholder={tr("searchPanel.include_e_g_ts_src")} spellCheck={false} value={s.include} onChange={(e) => setSearch({ include: e.target.value })} className={input} />
        </div>
        <div className={`${field} ml-6`}>
          <input aria-label={tr("searchPanel.files_to_exclude")} placeholder={tr("searchPanel.exclude_e_g_test_ts")} spellCheck={false} value={s.exclude} onChange={(e) => setSearch({ exclude: e.target.value })} className={input} />
        </div>
        <div className="ml-6 flex h-6 items-center gap-2 text-[12px] text-text-muted">
          <Switch label={tr("searchPanel.also_search_ignored_files")} checked={s.includeIgnored} onChange={(v) => setSearch({ includeIgnored: v })} />
          <span aria-hidden="true" className="cursor-default" onClick={() => setSearch({ includeIgnored: !s.includeIgnored })}>{tr("searchPanel.ignored_files_gitignore")}</span>
        </div>
      </div>
      {s.error && <p className="selectable whitespace-pre-wrap break-words px-3.5 pb-2 font-mono text-[11.5px] text-danger">{s.error}</p>}
      {status && (
        <p className="px-3.5 pb-1 text-[11.5px] text-text-muted">
          {status}{r.truncated && <span className="text-accent-2">{" "}{tr("searchPanel.results_truncated_over_10_000")}</span>}
        </p>
      )}
      <div ref={list} role="list" aria-label={tr("searchPanel.search_results")} onKeyDown={onListKey}
        onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
        className="relative min-h-0 flex-1 overflow-auto border-t border-border">
        <div style={{ height: rows.length * rowHeight + 2 * PAD }}>{rendered}</div>
      </div>
      {preview && <ReplacePreview files={preview} onClose={() => setPreview(null)} />}
      {menu.element}
    </div>
  );
}
