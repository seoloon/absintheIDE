import { invoke } from "@tauri-apps/api/core";

export interface PluginInfo {
  id: string; name: string; version: string; publisher: string; description: string;
  enabled: boolean; enabledHere: boolean; dev: boolean; canRollBack: boolean;
  origin: string | null; revoked: string | null; failed: string | null; granted: string[];
  status: { kind: "active" | "disabled" | "cycle" } | { kind: "incompatible"; needs: string; have: string } | { kind: "missingDependency"; id: string; req: string };
}
export interface Plan { id: string; name: string; version: string; publisher: string; newPermissions: string[] }
export interface Planned { source: string; origin: string | null; plan: Plan }
export type Source = { kind: "path"; path: string } | { kind: "git"; url: string } | { kind: "index"; index: string; id: string };
export interface IndexSource { url: string; key: string }
export interface Browse {
  entries: { index: string; id: string; name: string; description: string; publisher: string; version: string; installed: string | null }[];
  updates: [string, { id: string; from: string; to: string; newPermissions: string[] }][];
  errors: string[];
}
export type Change =
  | { kind: "install"; source: string; accepted: string[]; origin: string | null }
  | { kind: "enable"; id: string; enabled: boolean }
  | { kind: "enableHere"; id: string; enabled: boolean }
  | { kind: "revoke"; id: string; permission: string }
  | { kind: "rollback"; id: string }
  | { kind: "uninstall"; id: string }
  | { kind: "retry"; id: string };

export const plugins = {
  log: (id: string) => invoke<string>("plugin_log", { id }),
  list: (window: string) => invoke<PluginInfo[]>("plugins_list", { window }),
  plan: (source: Source) => invoke<Planned[]>("plugin_plan", { source }),
  change: (window: string, change: Change) => invoke<void>("plugin_change", { window, change }),
  browse: () => invoke<Browse>("plugins_browse"),
  indexes: () => invoke<IndexSource[]>("plugin_indexes"),
  setIndexes: (indexes: IndexSource[]) => invoke<void>("plugin_indexes_set", { indexes }),
};
