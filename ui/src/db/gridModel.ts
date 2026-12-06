// Pure part of the results grid (conception phase 5 §3.5): what a cell shows, column widths measured on a sample,
// the selection and what copying it gives (TSV, CSV, JSON, INSERT), and a local sort that keeps NULL last.
export type Cell = { kind: "null" } | { kind: "text"; text: string } | { kind: "truncated"; head: string; len: number };
export interface Column { name: string; ty: string }
export type Row = Cell[];

/** What the cell shows as text; `null` for SQL NULL. */
export const cellText = (c: Cell): string | null => (c.kind === "null" ? null : c.kind === "text" ? c.text : c.head);

const CHAR = 7.4;
/** Column widths in pixels from the header and the first `sample` rows (a long value does not widen it past `max`). */
export function columnWidths(columns: Column[], rows: Row[], sample = 200, min = 72, max = 360): number[] {
  return columns.map((c, i) => {
    let longest = c.name.length + 2;
    for (const r of rows.slice(0, sample)) longest = Math.max(longest, (r[i] ? cellText(r[i]) ?? "NULL" : "").split("\n")[0].length);
    return Math.round(Math.min(max, Math.max(min, longest * CHAR + 28)));
  });
}

/** A rectangle of cells, corners included, in any order. */
export interface Selection { r0: number; c0: number; r1: number; c1: number }
export const normalize = (s: Selection): Selection => ({ r0: Math.min(s.r0, s.r1), r1: Math.max(s.r0, s.r1), c0: Math.min(s.c0, s.c1), c1: Math.max(s.c0, s.c1) });
export const wholeRows = (r0: number, r1: number, columns: number): Selection => ({ r0, r1, c0: 0, c1: columns - 1 });
export const wholeColumn = (c: number, rows: number): Selection => ({ r0: 0, r1: Math.max(0, rows - 1), c0: c, c1: c });

export type CopyFormat = "tsv" | "csv" | "json" | "insert";

const sqlValue = (c: Cell) => { const t = cellText(c); return t === null ? "NULL" : `'${t.replace(/'/g, "''")}'`; };
const quoteIdent = (s: string) => `"${s.replace(/"/g, '""')}"`;
const csvField = (s: string) => (/[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

/** The selection as text. `table`: the name an `INSERT` targets (`table` when unknown). TSV and CSV leave NULL empty. */
export function copyText(columns: Column[], rows: Row[], sel: Selection, format: CopyFormat, table = "table"): string {
  const { r0, r1, c0, c1 } = normalize(sel);
  const cols = columns.slice(c0, c1 + 1);
  const picked = rows.slice(r0, r1 + 1).map((r) => r.slice(c0, c1 + 1));
  switch (format) {
    case "tsv": return picked.map((r) => r.map((c) => (cellText(c) ?? "").replace(/[\t\n\r]/g, " ")).join("\t")).join("\n");
    case "csv": return [cols.map((c) => csvField(c.name)), ...picked.map((r) => r.map((c) => csvField(cellText(c) ?? "")))].map((l) => l.join(",")).join("\r\n");
    case "json": return JSON.stringify(picked.map((r) => Object.fromEntries(cols.map((c, i) => [c.name, cellText(r[i])]))), null, 2);
    case "insert": return picked.map((r) => `INSERT INTO ${table} (${cols.map((c) => quoteIdent(c.name)).join(", ")}) VALUES (${r.map(sqlValue).join(", ")});`).join("\n");
  }
}

const NUMBER = /^-?\d+(\.\d+)?$/;
/** The row order (indices) for a local sort on column `col`: numbers by value when both look like numbers, else text;
 * NULL last whichever the direction. Stable. */
export function sortOrder(rows: Row[], col: number, dir: "asc" | "desc"): number[] {
  const sign = dir === "asc" ? 1 : -1;
  return rows.map((_, i) => i).sort((a, b) => {
    const [x, y] = [cellText(rows[a][col]), cellText(rows[b][col])];
    if (x === null || y === null) return x === y ? a - b : x === null ? 1 : -1;
    const d = NUMBER.test(x) && NUMBER.test(y) ? Number(x) - Number(y) : x.localeCompare(y, undefined, { numeric: true, sensitivity: "base" });
    return d * sign || a - b;
  });
}
