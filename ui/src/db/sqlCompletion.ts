// Completion of the SQL editor from the connection's schema (conception phase 5 §3.3): table names, the columns of a
// table (or alias) before a dot, and the columns of the tables the statement mentions. Pure: the editor feeds it.
export type Schema = Record<string, string[]>;
export interface Suggestion { label: string; type: "table" | "column"; detail?: string }

const WORD = "[A-Za-z_][A-Za-z0-9_$]*";
const RESERVED = new Set(["where", "on", "join", "left", "right", "inner", "outer", "cross", "full", "group", "order", "limit", "having", "union", "set", "using", "natural", "returning", "values", "select", "from"]);

/** `from t a`, `join t as a`: alias (or the table's own name) → table, for the statement text. */
export function tablesIn(sql: string, schema: Schema): Map<string, string> {
  const known = new Map(Object.keys(schema).map((t) => [t.toLowerCase(), t]));
  const out = new Map<string, string>();
  for (const m of sql.matchAll(new RegExp(`\\b(?:from|join|update|into)\\s+(?:"?(${WORD})"?\\.)?"?(${WORD})"?(?:\\s+(?:as\\s+)?"?(${WORD})"?)?`, "gi"))) {
    const table = known.get(m[2].toLowerCase());
    if (!table) continue;
    out.set(table.toLowerCase(), table);
    if (m[3] && !RESERVED.has(m[3].toLowerCase())) out.set(m[3].toLowerCase(), table);
  }
  return out;
}

/** The statement around `pos` (between the `;` before and after). */
export function statementAround(doc: string, pos: number): string {
  const start = doc.lastIndexOf(";", pos - 1) + 1;
  const end = doc.indexOf(";", pos);
  return doc.slice(start, end < 0 ? doc.length : end);
}

/** What to offer at `pos`: `from` (where the typed word starts) and the suggestions, or null. */
export function complete(schema: Schema, doc: string, pos: number, explicit = false): { from: number; options: Suggestion[] } | null {
  const before = doc.slice(0, pos);
  const stmt = statementAround(doc, pos);
  const scope = tablesIn(stmt, schema);
  const qualified = new RegExp(`"?(${WORD})"?\\.("?${WORD}"?|)$`).exec(before);
  if (qualified) {
    const table = scope.get(qualified[1].toLowerCase()) ?? Object.keys(schema).find((t) => t.toLowerCase() === qualified[1].toLowerCase());
    if (!table) return null;
    return { from: pos - qualified[2].length, options: schema[table].map((c) => ({ label: c, type: "column" as const, detail: table })) };
  }
  const word = new RegExp(`${WORD}$|$`).exec(before)![0];
  if (!word && !explicit) return null;
  const prefix = word.toLowerCase();
  const options: Suggestion[] = [];
  const seen = new Set<string>();
  for (const table of new Set(scope.values())) for (const c of schema[table]) if (!seen.has(c)) { seen.add(c); options.push({ label: c, type: "column", detail: table }); }
  for (const t of Object.keys(schema)) options.push({ label: t, type: "table" });
  return { from: pos - word.length, options: options.filter((o) => o.label.toLowerCase().startsWith(prefix) && o.label.toLowerCase() !== prefix) };
}
