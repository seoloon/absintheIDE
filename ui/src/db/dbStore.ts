// The window's view of the database connections (conception phase 5 §3): the core keeps the saved connections and the
// open ones (`db_*` commands, `dbChanged` event); this store mirrors them and loads the explorer's tree level by level,
// when a node is opened. Nothing connects before the user opens a connection.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { onCore } from "../lib/core.ts";
import { nodeKey, type EnvDiff, type EnvList, type ProvisionPlanInfo, type ProvisionSpec, type RedisReply, type RedisValue, type DbList, type DbNode, type Profile, type Suggestion, type TableInfo, type TreeState } from "./dbModel.ts";

import type { PanelInfo } from "../dock/types.ts";

export type QueryState =
  | { kind: "running" } | { kind: "paused"; rows: number } | { kind: "done"; rows: number; affected: number | null; durationMs: number }
  | { kind: "cancelled" } | { kind: "failed"; message: string; position: number | null };
export type RunReply = { kind: "started" } | { kind: "confirm"; statements: { text: string; reason: string; production: boolean; connection: string }[] };
export interface HistoryEntry { stmt: string; at: number; durationMs: number; rows: number | null; status: string }

export const db = {
  provisionPlan: (spec: ProvisionSpec) => invoke<ProvisionPlanInfo>("db_provision_plan", { spec }),
  provision: (window: string, spec: ProvisionSpec) => invoke<Profile>("db_provision", { window, spec }),
  envPreview: (window: string, file: string, variable: string, value: string) => invoke<EnvDiff>("env_preview", { window, file, variable, value }),
  envApply: (window: string, file: string, variable: string, value: string) => invoke<void>("env_apply", { window, file, variable, value }),
  envList: (window: string) => invoke<EnvList>("env_list", { window }),
  envSwitch: (window: string, name: string) => invoke<void>("env_switch", { window, name }),
  connectionUrl: (id: string) => invoke<string>("db_connection_url", { id }),
  redisScan: (id: string, pattern: string, cursor: number, count: number) => invoke<[number, string[]]>("redis_scan", { id, pattern, cursor, count }),
  redisValue: (id: string, key: string) => invoke<RedisValue>("redis_value", { id, key }),
  redisCommand: (id: string, line: string, confirmed: boolean) => invoke<RedisReply>("redis_command", { id, line, confirmed }),
  consoleOpen: (window: string, connection: string | null, text: string | null = null) => invoke<PanelInfo>("db_console_open", { window, connection, text }),
  consoleLoad: (console: string) => invoke<{ connection: string | null; text: string }>("db_console_load", { console }),
  consoleSave: (console: string, connection: string | null, text: string) => invoke<void>("db_console_save", { console, connection, text }),
  run: (console: string, connection: string, sql: string, confirmed: boolean) => invoke<RunReply>("db_run", { console, connection, sql, confirmed }),
  runControl: (console: string, command: "more" | "all" | "cancel", n: number | null = null) => invoke<void>("db_run_control", { console, command, n }),
  history: (connection: string, filter: string) => invoke<HistoryEntry[]>("db_history", { connection, filter }),
  exportTo: (connection: string, sql: string, format: "csv" | "json" | "markdown", path: string) => invoke<number>("db_export", { connection, sql, format, path }),
  statementAt: (connection: string, text: string, cursor: number) => invoke<string>("db_statement_at", { connection, text, cursor }),
  schema: (connection: string) => invoke<Record<string, string[]>>("db_schema", { connection }),
  list: () => invoke<DbList>("db_list"),
  save: (profile: Profile, password: string | null) => invoke<Profile>("db_save", { profile, password }),
  remove: (id: string) => invoke<void>("db_delete", { id }),
  parseUrl: (url: string) => invoke<{ profile: Profile; password: string | null }>("db_parse_url", { url }),
  test: (profile: Profile, password: string | null) => invoke<string>("db_test", { profile, password }),
  children: (id: string, path: string[]) => invoke<DbNode[]>("db_children", { id, path }),
  table: (id: string, path: string[]) => invoke<TableInfo>("db_table", { id, path }),
  close: (id: string) => invoke<void>("db_close", { id }),
  detect: (window: string) => invoke<Suggestion[]>("db_detect", { window }),
};

let list: DbList = { profiles: [], connected: [], withSecret: [] };
let suggestions: Suggestion[] = [];
const tree: TreeState = { children: {}, expanded: new Set() };
let loading = new Set<string>();
let failure: string | null = null;
type Structure = { id: string; path: string[]; info: TableInfo } | null;
let structure: Structure = null as Structure;
const listeners = new Set<() => void>();
type Snapshot = { list: DbList; suggestions: Suggestion[]; tree: TreeState; loading: Set<string>; failure: string | null; structure: Structure };
let current: Snapshot = { list, suggestions, tree, loading, failure, structure };
const publish = () => { current = { list, suggestions, tree: { children: { ...tree.children }, expanded: new Set(tree.expanded) }, loading: new Set(loading), failure, structure }; listeners.forEach((l) => l()); };
const subscribe = (l: () => void) => { listeners.add(l); return () => void listeners.delete(l); };
export const useDb = () => useSyncExternalStore(subscribe, () => current);

const fail = (e: unknown) => { failure = String(e); publish(); };

export async function reload(windowLabel: string) {
  try {
    list = await db.list();
    // A connection closed (idle, or by the user) starts again from the top on its next opening.
    for (const key of Object.keys(tree.children)) {
      const id = key.split("\u0001")[0];
      if (!list.connected.includes(id)) { delete tree.children[key]; tree.expanded.delete(key); }
    }
    suggestions = (await db.detect(windowLabel).catch(() => [])).filter((s) => !list.profiles.some((p) => p.engine === s.profile.engine && p.host === s.profile.host && p.port === s.profile.port && p.database === s.profile.database && p.path === s.profile.path));
    failure = null;
  } catch (e) {
    failure = String(e);
  }
  publish();
}

/** Mirrors the core until the returned function is called. */
export function startDb(windowLabel: string): () => void {
  const off = onCore(windowLabel, (e) => { if (e.type === "dbChanged") void reload(windowLabel); });
  void reload(windowLabel);
  return () => void off.then((f) => f());
}

/** Opens or closes a node (a connection: path `[]`), asking the core for its children the first time. */
export async function toggle(id: string, path: string[]) {
  const key = nodeKey(id, path);
  if (tree.expanded.has(key)) { tree.expanded.delete(key); return publish(); }
  tree.expanded.add(key);
  if (tree.children[key]) return publish();
  loading.add(key);
  publish();
  try {
    tree.children[key] = await db.children(id, path);
    failure = null;
  } catch (e) {
    tree.expanded.delete(key);
    failure = String(e);
  }
  loading.delete(key);
  publish();
}

export async function showStructure(id: string, path: string[]) {
  try {
    structure = { id, path, info: await db.table(id, path) };
    failure = null;
  } catch (e) {
    return fail(e);
  }
  publish();
}

export const hideStructure = () => { structure = null; publish(); };
