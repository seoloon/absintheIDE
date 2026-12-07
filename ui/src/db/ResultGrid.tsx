import { useMemo, useRef, useState } from "react";
import { cellText, columnWidths, copyText as copyCells, normalize, sortOrder, wholeColumn, wholeRows, type Cell, type Column, type CopyFormat, type Row, type Selection } from "./gridModel";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Copy, EyeOff, Maximize2, ArrowDownAZ, ArrowUpAZ } from "lucide-react";
import { copyText as clip, useFail } from "../lib/clipboard";
import { tr } from "../lib/i18n.ts";

const ROW = 28;
const NUM = /^-?\d+(\.\d+)?$/;

function CellView({ cell }: { cell: Cell }) {
  if (cell.kind === "null") return <span className="text-text-muted/60">NULL</span>;
  const t = cell.kind === "text" ? cell.text : cell.head;
  return <>{t.split("\n")[0]}{cell.kind === "truncated" && <span title={tr("resultGrid.bytes_truncated", { len: cell.len })} className="ml-1 text-accent-2">…</span>}</>;
}

/** The results table: rows windowed (only those in view exist), columns measured on a sample, NULL greyed, numbers on
 * the right, a click selects, Maj+click extends, Ctrl+C copies as TSV; the menus copy in other formats. */
export function ResultGrid({ columns, rows, table }: { columns: Column[]; rows: Row[]; table?: string }) {
  const fail = useFail();
  const menu = useContextMenu();
  const dialogs = useDialogs();
  const box = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  const [sel, setSel] = useState<Selection | null>(null);
  const [sort, setSort] = useState<{ col: number; dir: "asc" | "desc" } | null>(null);
  const [hidden, setHidden] = useState<Set<number>>(new Set());
  const widths = useMemo(() => columnWidths(columns, rows), [columns, rows.length === 0]); // eslint-disable-line react-hooks/exhaustive-deps
  const order = useMemo(() => (sort ? sortOrder(rows, sort.col, sort.dir) : null), [rows, sort]);
  const shown = columns.map((_, i) => i).filter((i) => !hidden.has(i));
  const at = (i: number) => (order ? rows[order[i]] : rows[i]);
  const view = (): Row[] => (order ? order.map((i) => rows[i]) : rows);
  const height = box.current?.clientHeight ?? 400;
  const first = Math.max(0, Math.floor(top / ROW) - 5);
  const last = Math.min(rows.length, Math.ceil((top + height) / ROW) + 5);
  const template = shown.map((i) => `${widths[i] ?? 120}px`).join(" ");
  const inSel = (r: number, c: number) => { if (!sel) return false; const n = normalize(sel); return r >= n.r0 && r <= n.r1 && c >= n.c0 && c <= n.c1; };
  const copy = (s: Selection, format: CopyFormat) => void clip(copyCells(columns, view(), s, format, table), fail);

  const pick = (e: React.MouseEvent, r: number, c: number) => setSel(e.shiftKey && sel ? { ...sel, r1: r, c1: c } : { r0: r, c0: c, r1: r, c1: c });
  const cellMenu = (e: React.MouseEvent, r: number, c: number) => {
    e.preventDefault();
    const s = inSel(r, c) && sel ? sel : { r0: r, c0: c, r1: r, c1: c };
    setSel(s);
    const row = wholeRows(r, r, columns.length);
    const full = at(r)[c];
    const entries: MenuEntry[] = [
      { type: "item", icon: Copy, key: "value", label: tr("resultGrid.copy_value"), onSelect: () => copy(s, "tsv") },
      { type: "item", icon: Copy, key: "json", label: tr("resultGrid.copy_row_as_json"), onSelect: () => copy(row, "json") },
      { type: "item", icon: Copy, key: "insert", label: tr("resultGrid.copy_row_as_insert"), onSelect: () => copy(row, "insert") },
      { type: "item", icon: Copy, key: "csv", label: tr("resultGrid.copy_selection_as_csv"), onSelect: () => copy(s, "csv") },
      { type: "separator", key: "s" },
      { type: "item", icon: Maximize2, key: "view", label: tr("resultGrid.open_viewer"), onSelect: () => void dialogs.confirm({ title: columns[c].name, body: <Viewer cell={full} />, confirmLabel: tr("resultGrid.close"), destructive: false }) },
    ];
    menu.open(e, entries);
  };
  const headMenu = (e: React.MouseEvent, c: number) => {
    e.preventDefault();
    menu.open(e, [
      { type: "item", icon: ArrowDownAZ, key: "asc", label: tr("resultGrid.sort_ascending"), onSelect: () => setSort({ col: c, dir: "asc" }) },
      { type: "item", icon: ArrowUpAZ, key: "desc", label: tr("resultGrid.sort_descending"), onSelect: () => setSort({ col: c, dir: "desc" }) },
      ...(sort?.col === c ? [{ type: "item" as const, icon: ArrowDownAZ, key: "unsort", label: tr("resultGrid.clear_sort"), onSelect: () => setSort(null) }] : []),
      { type: "item", icon: Copy, key: "name", label: tr("resultGrid.copy_name"), onSelect: () => void clip(columns[c].name, fail) },
      { type: "item", icon: EyeOff, key: "hide", label: tr("resultGrid.hide_column"), onSelect: () => setHidden((h) => new Set(h).add(c)) },
      ...(hidden.size ? [{ type: "item" as const, icon: EyeOff, key: "show", label: tr("resultGrid.show_all_columns"), onSelect: () => setHidden(new Set()) }] : []),
    ]);
  };

  return (
    <div ref={box} tabIndex={0} role="grid" aria-rowcount={rows.length} onScroll={(e) => setTop(e.currentTarget.scrollTop)}
      onKeyDown={(e) => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c" && sel) { e.preventDefault(); copy(sel, "tsv"); } }}
      className="selectable relative min-h-0 flex-1 overflow-auto outline-none">
      <div style={{ width: "max-content", minWidth: "100%" }}>
        <div role="row" className="sticky top-0 z-10 grid h-9 items-center border-b border-border bg-surface text-[11px] font-medium uppercase tracking-[0.05em] text-text-muted" style={{ gridTemplateColumns: template }}>
          {shown.map((c) => (
            <div key={c} role="columnheader" onClick={() => setSel(wholeColumn(c, rows.length))} onContextMenu={(e) => headMenu(e, c)} className="truncate px-3 hover:text-text">
              {columns[c].name}{sort?.col === c && (sort.dir === "asc" ? " ↑" : " ↓")}
            </div>
          ))}
        </div>
        <div style={{ height: rows.length * ROW, position: "relative" }}>
          {Array.from({ length: Math.max(0, last - first) }, (_, k) => first + k).map((r) => (
            <div key={r} role="row" className="absolute left-0 grid items-center border-b border-border/40 text-[12.5px]" style={{ top: r * ROW, height: ROW, gridTemplateColumns: template }}>
              {shown.map((c) => {
                const cell = at(r)[c];
                const text = cell && cellText(cell);
                return (
                  <div key={c} role="gridcell" aria-selected={inSel(r, c)} onMouseDown={(e) => e.button === 0 && pick(e, r, c)} onContextMenu={(e) => cellMenu(e, r, c)}
                    className={`h-full truncate px-3 leading-[27px] ${inSel(r, c) ? "bg-accent-muted" : ""} ${text !== null && text !== undefined && NUM.test(text) ? "text-right tabular-nums" : ""} ${cell?.kind === "text" || cell?.kind === "truncated" ? "text-text" : ""}`}>
                    {cell && <CellView cell={cell} />}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </div>
      {menu.element}
    </div>
  );
}

/** The whole value of a cell (a JSON document is shown indented). */
function Viewer({ cell }: { cell: Cell }) {
  const raw = cellText(cell);
  let shown = raw ?? "NULL";
  if (raw && /^\s*[[{]/.test(raw)) { try { shown = JSON.stringify(JSON.parse(raw), null, 2); } catch { /* not JSON: as it is */ } }
  return <pre className="selectable max-h-[55vh] overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text">{shown}{cell.kind === "truncated" ? tr("resultGrid.bytes_truncated_2", { len: cell.len }) : ""}</pre>;
}
