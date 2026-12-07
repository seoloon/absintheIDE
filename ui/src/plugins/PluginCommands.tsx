import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useDialogs } from "@coresys/cscl-ui";
import { Package } from "lucide-react";
import { registerCommand } from "../commands/registry";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { CHANGED, plugins, type Merged } from "./api";

/** The active plugins' commands in the palette, each under its plugin's name. */
export function PluginCommands() {
  const { windowLabel, dock } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  useEffect(() => {
    // What the plugins no longer declare stays listed but does nothing: the core refuses it.
    const run = (c: Merged["commands"][number]) => async () => {
      const file = (dock?.activePanel?.params as { info?: { kind: { path?: string } } } | undefined)?.info?.kind.path ?? null;
      try {
        if (c.item.terminal) return void (await invoke("plugin_run_terminal", { window: windowLabel, plugin: c.plugin, command: c.item.id, file }));
        const r = await invoke<{ output: string; notices: string[] }>("plugin_run_command", { window: windowLabel, plugin: c.plugin, command: c.item.id.slice(c.plugin.length + 1), args: JSON.stringify({ file }) });
        const text = [...r.notices, r.output].filter(Boolean).join("\n");
        if (text) void dialogs.confirm({ title: c.item.title, body: <pre className="selectable max-h-96 overflow-auto whitespace-pre-wrap text-xs">{text}</pre>, confirmLabel: "Fermer", destructive: false });
      } catch (e) {
        fail(e);
      }
    };
    const load = () => void plugins.merged().then((m) => {
      for (const c of m.commands) registerCommand({ id: `plugin.${c.item.id}`, title: c.item.title, category: c.plugin, icon: Package, run: run(c) });
    }, () => {});
    load();
    window.addEventListener(CHANGED, load);
    return () => window.removeEventListener(CHANGED, load);
  }, [windowLabel, dock, dialogs, fail]);
  return null;
}
