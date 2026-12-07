import { tr } from "../lib/i18n.ts";
// Pure part of the databases explorer (conception phase 5 §3): types of what the core sends, the badges of a
// connection, and the flat list of rows the lazy tree shows. No Tauri here, so it is tested with node.
export type Engine = "postgres" | "mysql" | "mariadb" | "sqlite" | "redis";
export type SslMode = "disable" | "prefer" | "require" | "verify-full";

export interface Profile {
  id: string; name: string; engine: Engine;
  host?: string | null; port?: number | null; database?: string | null; user?: string | null; secret?: string | null;
  ssl: SslMode; ca?: string | null; ssh?: string | null; path?: string | null; redisDb?: number | null;
  readOnly: boolean; production: boolean; color?: string | null; container?: string | null; temporary?: boolean;
}

export type NodeKind = "database" | "schema" | "folder" | "table" | "view" | "function" | "sequence" | "trigger" | "column";
export interface DbNode { path: string[]; kind: NodeKind; label: string; detail: string | null; count: number | null }
export interface ColumnInfo { name: string; ty: string; nullable: boolean; default: string | null; pk: boolean }
export interface TableInfo {
  columns: ColumnInfo[]; indexes: { name: string; unique: boolean; columns: string[] }[];
  foreignKeys: { columns: string[]; target: string; targetColumns: string[] }[]; ddl: string;
}
export interface DbList { profiles: Profile[]; connected: string[]; withSecret: string[] }
export interface Suggestion { source: string; profile: Profile; hadPassword: boolean }

export interface ProvisionSpec { engine: "postgres" | "mysql" | "mariadb" | "redis"; version: string; name: string; persistent: boolean }
export interface ProvisionPlanInfo { image: string; hostPort: number; volume: string | null; user: string | null; database: string | null; summary: string }
export interface EnvDiff { file: string; before: string | null; after: string; replaced: boolean; ignored: boolean | null }
export type EnvValue = { kind: "plain"; value: string } | { kind: "secret"; reference: string };
export interface Environment { name: string; vars: [string, EnvValue][]; services: unknown[]; connection: string | null }
export interface EnvList { environments: Environment[]; active: string }
export type Resp = { kind: "nil" } | { kind: "int"; value: number } | { kind: "text"; text: string } | { kind: "array"; items: Resp[] } | { kind: "error"; message: string };
export interface RedisValue { key: string; data: { type: string; [k: string]: unknown }; ttlMs: number | null; size: number; truncated: boolean }
export type RedisReply = { kind: "confirm"; reason: string } | { kind: "result"; resp: Resp };

export const ENGINES: Record<Engine, { label: string; badge: string; port: number | null }> = {
  postgres: { label: "PostgreSQL", badge: "PG", port: 5432 },
  mysql: { label: "MySQL", badge: "MYSQL", port: 3306 },
  mariadb: { label: "MariaDB", badge: "MARIADB", port: 3306 },
  sqlite: { label: "SQLite", badge: "SQLITE", port: null },
  redis: { label: "Redis", badge: "REDIS", port: 6379 },
};

/** The small caps next to a connection (Data.png): `PG`, `REDIS`, `SQLITE`, `SSH · LECTURE`, `PRODUCTION`. */
export function badges(p: Profile): string[] {
  const out = [ENGINES[p.engine].badge];
  if (p.container) out.push("DOCKER");
  if (p.temporary) out.push("TEST");
  if (p.ssh && p.readOnly) out.push(tr("db.badge_ssh_read_only"));
  else if (p.ssh) out.push("SSH");
  else if (p.readOnly) out.push(tr("db.badge_read_only"));
  if (p.production) out.push("PRODUCTION");
  return out;
}

const SEP = "\u0001";
export const nodeKey = (id: string, path: string[]) => `${id}${SEP}${path.join(SEP)}`;

export interface TreeState {
  /** Children loaded so far, by `nodeKey` (the connection itself: path `[]`). */
  children: Record<string, DbNode[]>;
  expanded: Set<string>;
}

export type Row =
  | { type: "connection"; key: string; depth: 0; profile: Profile }
  | { type: "node"; key: string; depth: number; id: string; node: DbNode };

/** The visible rows: a connection, then (when it is expanded and loaded) its nodes, depth first. Nothing is asked of a
 * server here: a node whose children were not loaded yet simply shows none. */
export function rows(profiles: Profile[], tree: TreeState): Row[] {
  const out: Row[] = [];
  const walk = (id: string, path: string[], depth: number) => {
    for (const node of tree.children[nodeKey(id, path)] ?? []) {
      const key = nodeKey(id, node.path);
      out.push({ type: "node", key, depth, id, node });
      if (tree.expanded.has(key)) walk(id, node.path, depth + 1);
    }
  };
  for (const profile of profiles) {
    const key = nodeKey(profile.id, []);
    out.push({ type: "connection", key, depth: 0, profile });
    if (tree.expanded.has(key)) walk(profile.id, [], 1);
  }
  return out;
}

/** Whether a node has something to open (columns are leaves). */
export const expandable = (n: DbNode) => n.kind !== "column" && n.kind !== "function" && n.kind !== "sequence" && n.kind !== "trigger";
export const isTable = (n: DbNode) => n.kind === "table" || n.kind === "view";

/** The URL-free line under a connection's name. */
export function target(p: Profile): string {
  if (p.engine === "sqlite") return p.path ?? "";
  return `${p.host ?? "localhost"}${p.port ? `:${p.port}` : ""}${p.database ? `/${p.database}` : ""}`;
}
