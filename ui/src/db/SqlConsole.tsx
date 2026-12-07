import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { EditorView, keymap, lineNumbers, highlightActiveLine, drawSelection } from "@codemirror/view";
import { EditorState, Compartment } from "@codemirror/state";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { autocompletion, type CompletionContext } from "@codemirror/autocomplete";
import { MariaSQL, MySQL, PostgreSQL, SQLite, sql } from "@codemirror/lang-sql";
import { save } from "@tauri-apps/plugin-dialog";
import { ChevronDown, Download, History as HistoryIcon, Play, Square } from "lucide-react";
import { Button, DropdownMenu, useDialogs } from "@coresys/cscl-ui";
import { cmTheme } from "../editor/cmTheme";
import { editorShortcuts } from "../workbench/editorKeys";
import { useShortcutLabel } from "../workbench/shortcuts";
import { Keys } from "../lib/Keys";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import { onCore } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { confirmBody } from "./ConfirmStatement";
import { HistoryDialog } from "./HistoryDialog";
import { ResultGrid } from "./ResultGrid";
import { db, startDb, useDb, type QueryState } from "./dbStore";
import type { Column, Row } from "./gridModel";
import { complete, type Schema } from "./sqlCompletion";
import { tr } from "../lib/i18n.ts";

interface Stmt { sql: string; columns: Column[]; rows: Row[]; state: QueryState }
interface Results { list: Stmt[]; active: number; running: boolean }
type Update =
  | { kind: "statement"; index: number; sql: string } | { kind: "columns"; index: number; columns: Column[] }
  | { kind: "rows"; index: number; from: number; rows: Row[] } | { kind: "state"; index: number; state: QueryState } | { kind: "finished" };

function reduce(s: Results, u: Update | { kind: "reset" } | { kind: "pick"; index: number }): Results {
  switch (u.kind) {
    case "reset": return { list: [], active: 0, running: true };
    case "pick": return { ...s, active: u.index };
    case "finished": return { ...s, running: false };
    case "statement": return { list: [...s.list.slice(0, u.index), { sql: u.sql, columns: [], rows: [], state: { kind: "running" } }], active: u.index, running: true };
    default: {
      const list = [...s.list];
      const cur = list[u.index];
      if (!cur) return s;
      if (u.kind === "columns") list[u.index] = { ...cur, columns: u.columns };
      else if (u.kind === "rows") list[u.index] = { ...cur, rows: cur.rows.length === u.from ? [...cur.rows, ...u.rows] : [...cur.rows.slice(0, u.from), ...u.rows] };
      else list[u.index] = { ...cur, state: u.state };
      return { ...s, list, running: s.running && u.kind !== "state" ? true : s.running };
    }
  }
}

const dialectOf = (engine?: string) => (engine === "postgres" ? PostgreSQL : engine === "mysql" ? MySQL : engine === "mariadb" ? MariaSQL : SQLite);
const summary = (s: Stmt) => {
  const st = s.state;
  if (st.kind === "done") return st.affected != null && s.columns.length === 0 ? tr("sqlConsole.rows_changed_ms", { affected: st.affected, durationMs: st.durationMs }) : tr("sqlConsole.rows_ms", { rows: st.rows, ms: st.durationMs });
  if (st.kind === "paused") return tr("sqlConsole.rows_loaded_paused", { rows: st.rows });
  if (st.kind === "cancelled") return tr("sqlConsole.cancelled_rows_read", { length: s.rows.length });
  if (st.kind === "failed") return tr("sqlConsole.error");
  return tr("sqlConsole.running");
};

/** Where the server says an error is (a byte offset in the statement), as « ligne L, colonne C ». */
function where(sqlText: string, byte: number | null): string {
  if (byte == null) return "";
  const head = new TextDecoder().decode(new TextEncoder().encode(sqlText).slice(0, byte));
  const lines = head.split("\n");
  return tr("sqlConsole.line_column", { line: lines.length, column: lines[lines.length - 1].length + 1 });
}

/** A SQL console (jet-01 Data, centre): the editor with completion from the schema, « Exécuter » (the statement under the
 * cursor, or the selection), the results below as a virtualized grid with paging, history and export. The core runs the
 * statements and holds the connection; this panel only shows. */
export function SqlConsole(props: IDockviewPanelProps<{ info: { kind: { type: "sqlConsole"; console: string } } }>) {
  const console_ = props.params.info.kind.console;
  const { windowLabel } = useWorkbench();
  const fail = useFail();
  const dialogs = useDialogs();
  const label = useShortcutLabel();
  const { list } = useDb();
  const [connection, setConnection] = useState<string | null>(null);
  const [res, dispatch] = useReducer(reduce, { list: [], active: 0, running: false });
  const [showHistory, setHistory] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const loaded = useRef(false);
  const schema = useRef<Schema>({});
  const connRef = useRef<string | null>(null);
  const lang = useRef(new Compartment());
  connRef.current = connection;
  const profile = list.profiles.find((p) => p.id === connection);

  useEffect(() => startDb(windowLabel), [windowLabel]);
  // The core's events for this console.
  useEffect(() => {
    const off = onCore(windowLabel, (e) => { if (e.type === "dbQuery" && e.console === console_) dispatch(e.update as Update); });
    return () => void off.then((f) => f());
  }, [windowLabel, console_]);

  const persist = useRef<ReturnType<typeof setTimeout>>(undefined);
  const saveNow = useCallback(() => { if (loaded.current && view.current) void db.consoleSave(console_, connRef.current, view.current.state.doc.toString()).catch(fail); }, [console_, fail]);

  const stop = useCallback(() => { void db.runControl(console_, "cancel").catch(() => {}); return true; }, [console_]);
  const run = useCallback(async (mode: "statement" | "all" | "explain" | "analyze") => {
    const v = view.current;
    const conn = connRef.current;
    if (!v || !conn) return setError(tr("sqlConsole.choose_a_connection_first"));
    setError(null);
    try {
      const sel = v.state.selection.main;
      let text = v.state.doc.toString();
      if (mode !== "all") {
        text = sel.empty ? await db.statementAt(conn, text, sel.head) : v.state.sliceDoc(sel.from, sel.to);
        if (mode === "explain" || mode === "analyze") {
          const engine = list.profiles.find((p) => p.id === conn)?.engine;
          text = `${engine === "sqlite" ? "EXPLAIN QUERY PLAN" : mode === "analyze" ? "EXPLAIN ANALYZE" : "EXPLAIN"} ${text}`;
        }
      }
      let reply = await db.run(console_, conn, text, false);
      if (reply.kind === "confirm") {
        const ok = await dialogs.confirm({ title: tr("sqlConsole.run_this_statement"), body: confirmBody(reply.statements), confirmLabel: tr("sqlConsole.run"), destructive: true });
        if (ok !== true) return;
        reply = await db.run(console_, conn, text, true);
      }
      // The first `statement` event (which may arrive before this call returns) starts the results over.
    } catch (e) {
      setError(String(e));
    }
  }, [console_, dialogs, list.profiles]);
  const runRef = useRef(run);
  runRef.current = run;

  // The editor, created once the console's text is read.
  useEffect(() => {
    let dead = false;
    void db.consoleLoad(console_).then(async (doc) => {
      if (dead || !host.current) return;
      setConnection(doc.connection);
      connRef.current = doc.connection;
      const source = async (ctx: CompletionContext) => {
        const r = complete(schema.current, ctx.state.doc.toString(), ctx.pos, ctx.explicit);
        return r && { from: r.from, options: r.options.map((o) => ({ label: o.label, type: o.type === "table" ? "class" : "property", detail: o.detail })), validFor: /^[\w$]*$/ };
      };
      view.current = new EditorView({
        parent: host.current,
        state: EditorState.create({
          doc: doc.text,
          extensions: [
            lineNumbers(), highlightActiveLine(), drawSelection(), history(),
            keymap.of([indentWithTab, ...defaultKeymap, ...historyKeymap]),
            editorShortcuts({ sqlRun: () => void runRef.current("statement"), sqlRunAll: () => void runRef.current("all"), stopTask: stop }),
            lang.current.of(sql({ dialect: dialectOf(undefined) })),
            autocompletion({ override: [source], activateOnTyping: true }),
            cmTheme,
            EditorView.updateListener.of((u) => { if (u.docChanged) { clearTimeout(persist.current); persist.current = setTimeout(saveNow, 300); } }),
          ],
        }),
      });
      loaded.current = true;
    }, fail);
    return () => { dead = true; clearTimeout(persist.current); saveNow(); view.current?.destroy(); view.current = null; loaded.current = false; };
  }, [console_]); // eslint-disable-line react-hooks/exhaustive-deps

  // Dialect and schema follow the connection.
  useEffect(() => {
    view.current?.dispatch({ effects: lang.current.reconfigure(sql({ dialect: dialectOf(profile?.engine) })) });
  }, [profile?.engine, res.running, connection]);
  useEffect(() => {
    schema.current = {};
    if (connection && profile && profile.engine !== "redis") void db.schema(connection).then((s) => { schema.current = s; }, () => {});
  }, [connection, profile?.engine]); // eslint-disable-line react-hooks/exhaustive-deps

  const choose = (id: string) => { setConnection(id); connRef.current = id; saveNow(); };
  const current = res.list[res.active];
  const exportAs = async (format: "csv" | "json" | "markdown") => {
    if (!current || !connection) return;
    const ext = { csv: "csv", json: "json", markdown: "md" }[format];
    const path = await save({ defaultPath: `resultat.${ext}`, filters: [{ name: format.toUpperCase(), extensions: [ext] }] });
    if (path) db.exportTo(connection, current.sql, format, path).then((n) => dialogs.confirm({ title: tr("sqlConsole.export_finished"), body: tr("sqlConsole.rows_written_to", { n, path }), confirmLabel: tr("sqlConsole.close"), destructive: false }), fail);
  };
  const connItems = useMemo(() => list.profiles.filter((p) => p.engine !== "redis").map((p) => ({ type: "item" as const, key: p.id, label: p.name, onSelect: () => choose(p.id) })), [list.profiles]); // eslint-disable-line react-hooks/exhaustive-deps

  const st = current?.state;
  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <DropdownMenu items={connItems.length ? connItems : [{ type: "item", key: "none", label: tr("sqlConsole.no_sql_connection"), disabled: true, onSelect: () => {} }]} trigger={(open) => (
          <button type="button" onClick={open} className="inline-flex h-7 items-center gap-1.5 rounded-full border border-border px-3 text-[12px] text-text hover:bg-surface-hover">
            <span aria-hidden className={`size-2 rounded-full ${connection && list.connected.includes(connection) ? "bg-accent" : "bg-text-muted/60"}`} />
            {profile ? profile.name : tr("sqlConsole.choose_a_connection")}<ChevronDown size={13} strokeWidth={1.75} />
          </button>
        )} />
        <span className="flex-1" />
        {res.running && (
          <Tooltip label={tr("sqlConsole.stop_query")} shortcut={label("stopTask")}><Button variant="secondary" onClick={() => void stop()}><Square size={13} strokeWidth={1.75} />{tr("sqlConsole.stop")}</Button></Tooltip>
        )}
        <DropdownMenu items={[
          { type: "item", key: "all", label: tr("sqlConsole.run_the_whole_script"), onSelect: () => void run("all") },
          { type: "item", key: "explain", label: tr("sqlConsole.explain"), onSelect: () => void run("explain") },
          { type: "item", key: "analyze", label: tr("sqlConsole.explain_and_analyze_runs_the"), onSelect: () => void run("analyze") },
        ]} trigger={(open) => (
          <Tooltip label={tr("sqlConsole.more_run_actions")}><button type="button" aria-label={tr("sqlConsole.more_run_actions")} onClick={open} className="inline-flex h-8 w-7 items-center justify-center rounded-md text-text-muted hover:bg-surface-hover hover:text-text"><ChevronDown size={14} strokeWidth={1.75} /></button></Tooltip>
        )} />
        <Tooltip label={tr("sqlConsole.run_statement")}><Button onClick={() => void run("statement")} disabled={!connection}><Play size={13} strokeWidth={1.75} fill="currentColor" />{tr("sqlConsole.run")}<Keys label={label("sqlRun")} /></Button></Tooltip>
      </div>
      <div ref={host} className="min-h-[120px] flex-[2] overflow-auto" />
      {error && <p className="selectable shrink-0 border-t border-border px-3 py-2 text-[12px] text-danger">{error}</p>}
      <section aria-label={tr("sqlConsole.results")} className="flex min-h-[120px] flex-[3] flex-col border-t border-border">
        <div className="flex h-10 shrink-0 items-center gap-3 px-3 text-[12px] text-text-muted">
          <span className="text-[13px] font-medium text-text">{tr("sqlConsole.results")}</span>
          {current && <span>{summary(current)}</span>}
          <span className="flex-1" />
          {st?.kind === "paused" && (<>
            <button type="button" className="hover:text-text" onClick={() => void db.runControl(console_, "more", 5000).catch(fail)}>{tr("sqlConsole.load_more")}</button>
            <button type="button" className="hover:text-text" onClick={() => void db.runControl(console_, "all").catch(fail)}>{tr("sqlConsole.load_all")}</button>
          </>)}
          <button type="button" disabled={!connection} className="inline-flex items-center gap-1 hover:text-text" onClick={() => setHistory(true)}><HistoryIcon size={13} strokeWidth={1.75} />{tr("sqlConsole.history")}</button>
          <DropdownMenu items={[
            { type: "item", key: "csv", label: "CSV", onSelect: () => void exportAs("csv") },
            { type: "item", key: "json", label: "JSON", onSelect: () => void exportAs("json") },
            { type: "item", key: "md", label: "Markdown", onSelect: () => void exportAs("markdown") },
          ]} trigger={(open) => <button type="button" disabled={!current || current.columns.length === 0} onClick={open} className="inline-flex items-center gap-1 hover:text-text disabled:opacity-50"><Download size={13} strokeWidth={1.75} />{tr("sqlConsole.export")}</button>} />
        </div>
        {res.list.length > 1 && (
          <div role="tablist" className="flex shrink-0 gap-1 px-2.5 pb-1.5">
            {res.list.map((s, i) => <button key={i} type="button" role="tab" aria-selected={i === res.active} onClick={() => dispatch({ kind: "pick", index: i })} className={`max-w-[200px] truncate rounded-md px-2.5 py-1 font-mono text-[11.5px] ${i === res.active ? "bg-accent-muted text-accent" : "text-text-muted hover:text-text"}`}>{i + 1} · {s.sql.replace(/\s+/g, " ")}</button>)}
          </div>
        )}
        {st?.kind === "failed" && <p className="selectable m-3 whitespace-pre-wrap break-words text-[12.5px] text-danger">{st.message}{where(current.sql, st.position)}</p>}
        {current && st?.kind !== "failed" && current.columns.length > 0 && <ResultGrid columns={current.columns} rows={current.rows} />}
        {current && st?.kind === "done" && current.columns.length === 0 && <p className="m-3 text-[12.5px] text-text-muted">{tr("sqlConsole.statement_executed")}{st.affected != null ? tr("sqlConsole.rows_changed", { affected: st.affected }) : ""}.</p>}
        {!current && <p className="m-3 text-[12.5px] text-text-muted">{tr("sqlConsole.run_a_statement_to_see")}</p>}
      </section>
      {showHistory && connection && <HistoryDialog connection={connection} name={profile?.name ?? ""} onClose={() => setHistory(false)} onInsert={(t) => { const v = view.current; if (v) v.dispatch({ changes: { from: v.state.doc.length, insert: `${v.state.doc.length ? "\n\n" : ""}${t};` } }); }} />}
    </div>
  );
}
