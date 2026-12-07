import { invoke } from "@tauri-apps/api/core";

export interface PluginInfo {
  id: string; name: string; version: string; publisher: string; description: string;
  enabled: boolean; dev: boolean; canRollBack: boolean; granted: string[];
  status: { kind: "active" | "disabled" | "cycle" } | { kind: "incompatible"; needs: string; have: string } | { kind: "missingDependency"; id: string; req: string };
}
export interface Merged {
  themes: { id: string; label: string; kind: string }[];
  commands: { plugin: string; item: { id: string; title: string; terminal: string[] | null; wasm: boolean } }[];
  problems: { plugin: string; message: string }[];
}
export type Change =
  | { kind: "install"; source: string; accepted: string[] }
  | { kind: "enable"; id: string; enabled: boolean }
  | { kind: "revoke"; id: string; permission: string }
  | { kind: "rollback"; id: string }
  | { kind: "uninstall"; id: string };

/** Fired after any change to the installed plugins (commands and themes are read again). */
export const CHANGED = "absinthe:plugins";

export const plugins = {
  list: () => invoke<PluginInfo[]>("plugins_list"),
  merged: () => invoke<Merged>("plugins_merged"),
  plan: (source: string) => invoke<{ id: string; name: string; version: string; publisher: string; newPermissions: string[] }>("plugin_plan", { source }),
  change: async (change: Change) => {
    await invoke("plugin_change", { change });
    window.dispatchEvent(new Event(CHANGED));
  },
};
