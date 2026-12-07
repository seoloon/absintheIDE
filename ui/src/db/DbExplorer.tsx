import { useEffect, useMemo, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ChevronDown, ChevronRight, Columns3, Copy, Database, KeyRound, Plug, PlugZap, Box, Plus, SquareTerminal, Table2, Pencil, Trash2, Eye, X } from "lucide-react";
import { Button, IconButton, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { copyText, useFail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { PanelHeading } from "../dock/PanelHeading";
import { useWorkbench } from "../workbench/context";
import { ConnectionDialog } from "./ConnectionDialog";
import { CreateTestDbDialog } from "./CreateTestDbDialog";
import { RedisBrowser } from "./RedisBrowser";
import { RedisConsole } from "./RedisConsole";
import { db, hideStructure, reload, showStructure, startDb, toggle, useDb } from "./dbStore";
import { badges, expandable, isTable, nodeKey, rows, target, type DbNode, type Profile, type TableInfo } from "./dbModel";
import { tr } from "../lib/i18n.ts";

const caps = "inline-flex h-[20px] shrink-0 items-center rounded-full border border-border px-2 text-[10px] font-medium uppercase tracking-[0.04em] text-text-muted";
const warn = "border-accent-2/50 text-accent-2";
const kindIcon = (n: DbNode) => (isTable(n) ? <Table2 size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" /> : n.kind === "column" ? <Columns3 size={13} strokeWidth={1.75} className="shrink-0 text-text-muted" /> : null);

function Structure({ id, path, info, open }: { id: string; path: string[]; info: TableInfo; open: (path: string[]) => void }) {
  const fail = useFail();
  const name = path[path.length - 1];
  const schema = path.length > 2 ? path[0] : "";
  const th = "px-2 py-1 text-left text-[10.5px] font-medium uppercase tracking-[0.05em] text-text-muted";
  return (
    <section aria-label="Structure" className="mx-2.5 mb-2.5 flex min-h-[160px] flex-1 flex-col overflow-hidden rounded-lg border border-border bg-bg">
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-border px-3 text-[12px] text-text-muted">
        <span className="truncate">{tr("dbExplorer.structure")}{" "}{schema ? `${schema}.` : ""}{name}</span>
        <IconButton aria-label={tr("dbExplorer.close_structure")} size="sm" variant="ghost" onClick={hideStructure}><X size={14} strokeWidth={1.75} /></IconButton>
      </div>
      <div className="selectable min-h-0 flex-1 overflow-auto p-2 text-[12px]">
        <table className="w-full border-collapse"><thead><tr><th className={th}>{tr("dbExplorer.column")}</th><th className={th}>Type</th><th className={th}>{tr("dbExplorer.default")}</th></tr></thead>
          <tbody>{info.columns.map((c) => (
            <tr key={c.name} className="border-t border-border/50">
              <td className="px-2 py-1 font-mono text-text">{c.pk && <KeyRound size={11} strokeWidth={1.75} className="mr-1 inline text-accent" aria-label={tr("dbExplorer.primary_key")} />}{c.name}</td>
              <td className="px-2 py-1 font-mono text-text-muted">{c.ty}{c.nullable ? "" : " · NOT NULL"}</td>
              <td className="px-2 py-1 font-mono text-text-muted">{c.default ?? ""}</td>
            </tr>))}</tbody></table>
        {info.indexes.length > 0 && <><h3 className={`${th} mt-2`}>Index</h3>{info.indexes.map((i) => <div key={i.name} className="px-2 py-0.5 font-mono text-text-muted"><span className="text-text">{i.name}</span> ({i.columns.join(", ")}){i.unique ? " · unique" : ""}</div>)}</>}
        {info.foreignKeys.length > 0 && <><h3 className={`${th} mt-2`}>{tr("dbExplorer.foreign_keys")}</h3>{info.foreignKeys.map((f, n) => {
          const t = f.target.split(".");
          return <div key={n} className="px-2 py-0.5 font-mono text-text-muted">({f.columns.join(", ")}) → <button type="button" className="text-accent hover:underline" onClick={() => open(t.length > 1 ? [t[0], "Tables", t[1]] : [...path.slice(0, -1), t[0]])}>{f.target}</button> ({f.targetColumns.join(", ")})</div>;
        })}</>}
        {info.ddl && <><div className="mt-2 flex items-center justify-between"><h3 className={th}>DDL</h3><IconButton aria-label={tr("dbExplorer.copy_ddl")} size="sm" variant="ghost" onClick={() => void copyText(info.ddl, fail)}><Copy size={13} strokeWidth={1.75} /></IconButton></div><pre className="whitespace-pre-wrap break-all rounded-md bg-surface-raised px-2 py-1.5 font-mono text-[11.5px] text-text">{info.ddl}</pre></>}
        <span hidden>{id}</span>
      </div>
    </section>
  );
}

/** « Bases de données » (jet-01 Data, left column): the saved connections, opened lazily level by level; the project's
 * suggestions; a table's structure. Nothing connects before a connection is opened. */
export function DbExplorer(props: IDockviewPanelProps) {
  const { windowLabel } = useWorkbench();
  const fail = useFail();
  const dialogs = useDialogs();
  const menu = useContextMenu();
  const { list, suggestions, tree, loading, failure, structure } = useDb();
  const [editing, setEditing] = useState<{ profile?: Profile } | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [testDb, setTestDb] = useState(false);
  const [redisConsole, setRedisConsole] = useState<Profile | null>(null);
  useEffect(() => startDb(windowLabel), [windowLabel]);
  const flat = useMemo(() => rows(list.profiles, tree), [list.profiles, tree]);

  const remove = async (p: Profile) => {
    const ok = await dialogs.confirm({ title: tr("dbExplorer.delete_connection", { name: p.name }), body: <span>{tr("dbExplorer.the_connection_and_its_saved")}</span>, confirmLabel: tr("dbExplorer.delete"), destructive: true });
    if (ok === true) void db.remove(p.id).catch(fail);
  };
  const connectionMenu = (e: React.MouseEvent, p: Profile) => {
    e.preventDefault();
    const open = list.connected.includes(p.id);
    const entries: MenuEntry[] = [
      open ? { type: "item", icon: PlugZap, key: "close", label: tr("dbExplorer.disconnect"), onSelect: () => void db.close(p.id).catch(fail) } : { type: "item", icon: Plug, key: "open", label: tr("dbExplorer.connect"), onSelect: () => void toggle(p.id, []) },
      ...(p.engine !== "redis" ? [{ type: "item" as const, icon: SquareTerminal, key: "console", label: tr("dbExplorer.open_a_sql_console"), onSelect: () => console_(p.id) }]
        : [{ type: "item" as const, icon: SquareTerminal, key: "redis", label: tr("dbExplorer.redis_console"), onSelect: () => setRedisConsole(p) }]),
      { type: "item", icon: Pencil, key: "edit", label: tr("dbExplorer.edit"), onSelect: () => setEditing({ profile: p }) },
      { type: "item", icon: Copy, key: "name", label: tr("dbExplorer.copy_name"), onSelect: () => void copyText(p.name, fail) },
      { type: "separator", key: "s" },
      { type: "item", icon: Trash2, key: "rm", label: tr("dbExplorer.delete_2"), danger: true, onSelect: () => void remove(p) },
    ];
    menu.open(e, entries);
  };
  const console_ = (id: string | null, text: string | null = null) => void db.consoleOpen(windowLabel, id, text).catch(fail);
  const nodeMenu = (e: React.MouseEvent, id: string, n: DbNode) => {
    e.preventDefault();
    const entries: MenuEntry[] = [
      ...(isTable(n) ? [
        { type: "item" as const, icon: Eye, key: "structure", label: tr("dbExplorer.view_structure"), onSelect: () => void showStructure(id, n.path) },
        // Written in a console, never run behind the user's back.
        { type: "item" as const, icon: SquareTerminal, key: "select", label: tr("dbExplorer.write_select_in_a_console"), onSelect: () => console_(id, `SELECT *
FROM ${list.profiles.find((p) => p.id === id)?.engine === "mysql" || list.profiles.find((p) => p.id === id)?.engine === "mariadb" ? `\`${n.label}\`` : `"${n.label}"`}
LIMIT 100;`) },
      ] : []),
      { type: "item", icon: Copy, key: "name", label: tr("dbExplorer.copy_name"), onSelect: () => void copyText(n.label, fail) },
      { type: "item", icon: Copy, key: "path", label: tr("dbExplorer.copy_full_name"), onSelect: () => void copyText(n.path.filter((p) => !["Tables", "Views", "Functions", "Sequences"].includes(p)).join("."), fail) },
    ];
    menu.open(e, entries);
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">{tr("dbExplorer.databases")}</span>
        <Tooltip label={tr("dbExplorer.new_sql_console")} side="top"><IconButton aria-label={tr("dbExplorer.new_sql_console")} size="sm" variant="ghost" onClick={() => console_(list.profiles.find((p) => p.engine !== "redis")?.id ?? null)}><SquareTerminal size={15} strokeWidth={1.75} /></IconButton></Tooltip>
        <Tooltip label={tr("dbExplorer.new_connection")} side="top"><IconButton aria-label={tr("dbExplorer.new_connection")} size="sm" variant="ghost" onClick={() => setEditing({})}><Plus size={15} strokeWidth={1.75} /></IconButton></Tooltip>
      </PanelHeading>
      <div role="tree" className="min-h-0 flex-1 overflow-auto py-1">
        {failure && <p className="selectable mx-3.5 my-2 text-[12px] text-danger">{failure}</p>}
        {list.profiles.length === 0 && suggestions.length === 0 && (
          <div className="flex flex-col items-start gap-3 p-3.5 text-[12px] text-text-muted">
            <p>{tr("dbExplorer.no_connection_add_a_postgresql")}</p>
            <Button onClick={() => setEditing({})}>{tr("dbExplorer.new_connection")}</Button>
          </div>
        )}
        {flat.map((r) => {
          if (r.type === "connection") {
            const redis = r.profile.engine === "redis";
            const p = r.profile;
            const open = tree.expanded.has(r.key);
            const on = list.connected.includes(p.id);
            return (
              <div key={r.key}>
              <div role="treeitem" aria-expanded={open} tabIndex={0} onClick={() => void toggle(p.id, [])} onContextMenu={(e) => connectionMenu(e, p)} onKeyDown={(e) => { if (e.key === "Enter") void toggle(p.id, []); }}
                title={target(p)} className="mx-1.5 flex h-[34px] cursor-default items-center gap-1.5 rounded-md px-2 hover:bg-surface-hover">
                {open ? <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" /> : <ChevronRight size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />}
                <span aria-hidden className={`size-2 shrink-0 rounded-full ${on ? "bg-accent" : "bg-text-muted/60"}`} />
                <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-text">{p.name}</span>
                {badges(p).map((b) => <span key={b} className={`${caps} ${b.startsWith("SSH") || b === tr("db.badge_read_only") || b === "PRODUCTION" ? warn : ""}`}>{b}</span>)}
              </div>
              {redis && open && <RedisBrowser id={p.id} />}
              </div>
            );
          }
          const { node, id } = r;
          const open = tree.expanded.has(r.key);
          const can = expandable(node);
          return (
            <div key={r.key} role="treeitem" aria-expanded={can ? open : undefined} aria-selected={selected === r.key} tabIndex={0}
              onClick={() => { setSelected(r.key); if (can && !isTable(node)) void toggle(id, node.path); else if (isTable(node)) void showStructure(id, node.path); }}
              onDoubleClick={() => { if (isTable(node)) void toggle(id, node.path); }}
              onContextMenu={(e) => nodeMenu(e, id, node)}
              style={{ paddingLeft: 8 + r.depth * 14 }} className={`mx-1.5 flex h-[30px] cursor-default items-center gap-1.5 rounded-md pr-2 ${selected === r.key ? "bg-accent-muted" : "hover:bg-surface-hover"}`}>
              {can ? (open ? <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" /> : <ChevronRight size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />) : <span className="w-3.5 shrink-0" />}
              {kindIcon(node)}
              <span className="min-w-0 flex-1 truncate text-[13px] text-text">{node.label}{node.count != null && <span className="ml-1.5 text-text-muted">{node.count}</span>}</span>
              {node.detail && <span className="max-w-[40%] shrink-0 truncate font-mono text-[11px] text-text-muted">{node.detail}</span>}
              {loading.has(r.key) && <span className="text-[11px] text-text-muted">…</span>}
            </div>
          );
        })}
        {list.profiles.some((p) => loading.has(nodeKey(p.id, []))) && <p className="mx-3.5 my-1 text-[11px] text-text-muted">{tr("dbExplorer.connecting")}</p>}
        {suggestions.length > 0 && (
          <div className="mt-2">
            <div className="flex h-8 items-center px-3 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("dbExplorer.project_suggestions")}</div>
            {suggestions.map((s) => (
              <div key={s.source + s.profile.name} className="mx-1.5 flex min-h-[40px] items-center gap-2 rounded-md px-2.5 py-1 hover:bg-surface-hover">
                <Database size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
                <div className="min-w-0 flex-1"><div className="truncate text-[13px] text-text">{s.profile.name}</div><div className="truncate text-[11px] text-text-muted">{s.source}</div></div>
                <Button size="sm" variant="secondary" onClick={() => setEditing({ profile: { ...s.profile, id: "" } })}>{tr("dbExplorer.add")}</Button>
              </div>
            ))}
          </div>
        )}
      </div>
      {structure && <Structure id={structure.id} path={structure.path} info={structure.info} open={(path) => void showStructure(structure.id, path)} />}
      <div className="shrink-0 border-t border-border p-3.5">
        <Button variant="secondary" className="w-full" onClick={() => setTestDb(true)}><Box size={14} strokeWidth={1.75} />{tr("dbExplorer.create_a_test_database")}</Button>
        <p className="mt-2.5 text-[12px] leading-snug text-text-muted">{tr("dbExplorer.a_temporary_docker_container_with")}</p>
      </div>
      {menu.element}
      {testDb && <CreateTestDbDialog onClose={() => { setTestDb(false); void reload(windowLabel); }} />}
      {redisConsole && <RedisConsole id={redisConsole.id} name={redisConsole.name} onClose={() => setRedisConsole(null)} />}
      {editing && <ConnectionDialog initial={editing.profile} hasSecret={!!editing.profile && list.withSecret.includes(editing.profile.id)} onClose={() => { setEditing(null); void reload(windowLabel); }} />}
    </div>
  );
}
