import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Button, useDialogs } from "@coresys/cscl-ui";
import { Package } from "lucide-react";
import { getCommand, registerCommand } from "../commands/registry";
import { editorCommands } from "../editor/commands";
import { userKeybindings } from "../workbench/shortcuts";
import { bindingsInUse, isMac, keysMatch } from "../workbench/keymap";
import { useWorkbench } from "../workbench/context";
import { relativePath } from "../lib/paths";
import { pluginBindings, toChanges, type Edit } from "./contributions";
import { contributions, subscribeContributions, watchContributions } from "./store";
import { OUTPUT, runPluginCommand } from "./run";
import { tr } from "../lib/i18n.ts";

type Action =
  | { kind: "notice"; plugin: string; message: string }
  | { kind: "edit"; path: string; edits: Edit[] }
  | { kind: "panel"; plugin: string; panel: string; message: string }
  | { kind: "pick"; id: number; plugin: string; title: string; items: string[] };

/** Messages a plugin sends to its panels, relayed to them. */
export const TO_PANEL = "absinthe:plugin-panel";

/** Everything the plugins do in this window: commands, panels to open, shortcuts, notices, edits and choices. */
export function PluginHost() {
  const { windowLabel, workspace, dock } = useWorkbench();
  const merged = useSyncExternalStore(subscribeContributions, contributions);
  const dialogs = useDialogs();
  const [notices, setNotices] = useState<{ id: number; plugin: string; message: string }[]>([]);
  const [pick, setPick] = useState<Extract<Action, { kind: "pick" }> | null>(null);

  const asked = useRef<number | null>(null);
  useEffect(() => watchContributions(windowLabel), [windowLabel]);

  // The active editor's file and selection, as a command gets them.
  const context = () => {
    const active = dock?.activePanel;
    const kind = (active?.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind;
    const view = editorCommands(active?.id)?.view;
    const sel = view?.state.selection.main;
    return { window: windowLabel, file: kind?.path ?? null, selection: view && sel && !sel.empty ? view.state.sliceDoc(sel.from, sel.to) : null };
  };

  useEffect(() => {
    const removals = merged.commands.map(({ plugin, item }) =>
      registerCommand({ id: `plugin.${item.id}`, title: item.title, category: plugin, icon: Package, run: () => runPluginCommand(plugin, item, context()) }));
    for (const { plugin, item } of merged.panels) {
      removals.push(registerCommand({
        id: `plugin-panel.${plugin}.${item.id}`, title: tr("pluginHost.open_panel", { title: item.title }), category: plugin, icon: Package,
        run: async () => {
          const open = dock?.panels.find((p) => {
            const k = (p.params as { info?: { kind: { type: string; plugin?: string; panel?: string } } } | undefined)?.info?.kind;
            return k?.type === "plugin" && k.plugin === plugin && k.panel === item.id;
          });
          if (open) return open.api.setActive();
          await invoke<{ id: string }>("add_panel", { window: windowLabel, kind: { type: "plugin", plugin, panel: item.id, title: item.title }, drop: null }).then((p) => dock?.getPanel(p.id)?.api.setActive());
        },
      }));
    }
    return () => removals.forEach((remove) => remove());
    // `context` reads the dock when a command runs.
  }, [merged, windowLabel, dock]);

  // The plugins' shortcuts: after the built-in ones (never the same keys).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.defaultPrevented) return;
      const found = pluginBindings(merged, bindingsInUse(), userKeybindings(), isMac).bindings.find((b) => keysMatch(e, b.combo, isMac));
      const command = found && getCommand(`plugin.${found.command}`);
      if (!command) return;
      e.preventDefault();
      e.stopPropagation();
      void command.run({ windowLabel });
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [merged, windowLabel]);

  useEffect(() => {
    let id = 0;
    const off = getCurrentWebviewWindow().listen<Action>("plugin-action", ({ payload }) => {
      if (payload.kind === "notice") {
        const notice = { id: ++id, plugin: payload.plugin, message: payload.message };
        setNotices((all) => [...all.slice(-3), notice]);
        setTimeout(() => setNotices((all) => all.filter((n) => n.id !== notice.id)), 8000);
      } else if (payload.kind === "panel") {
        window.dispatchEvent(new CustomEvent(TO_PANEL, { detail: payload }));
      } else if (payload.kind === "pick") {
        // One choice at a time: the one it replaces is answered, its plugin does not wait.
        if (asked.current !== null) void invoke("plugin_pick_answer", { id: asked.current, choice: null });
        asked.current = payload.id;
        setPick(payload);
      } else {
        // Only an open editor: the change is a local one, undone by Ctrl+Z, saved by the user.
        const panel = dock?.panels.find((p) => {
          const path = (p.params as { info?: { kind: { path?: string } } } | undefined)?.info?.kind.path;
          return path && relativePath(path, workspace.root).replace(/\\/g, "/") === payload.path;
        });
        const view = editorCommands(panel?.id)?.view;
        if (view) view.dispatch({ changes: toChanges(view.state.doc, payload.edits), userEvent: "plugin" });
        else setNotices((all) => [...all.slice(-3), { id: ++id, plugin: "Plugin", message: tr("pluginHost.open_to_edit_it", { path: payload.path }) }]);
      }
    });
    const note = (plugin: string, message: string) => setNotices((all) => [...all.slice(-3), { id: ++id, plugin, message }]);
    const offUpdates = getCurrentWebviewWindow().listen<number>("plugin-updates", (e) => note("Plugins", tr("pluginHost.update_s_available_settings_plugins", { payload: e.payload })));
    // The first launch of a new version may have put a module aside.
    const modules = setTimeout(() => void invoke<string[]>("take_module_notices").then((all) => all.forEach((m) => note("Modules", m)), () => {}), 4000);
    const output = (e: Event) => {
      const { title, text } = (e as CustomEvent<{ title: string; text: string }>).detail;
      void dialogs.confirm({ title, body: <pre className="selectable max-h-96 overflow-auto whitespace-pre-wrap text-xs">{text}</pre>, confirmLabel: tr("pluginHost.close"), destructive: false });
    };
    window.addEventListener(OUTPUT, output);
    return () => {
      void off.then((f) => f());
      void offUpdates.then((f) => f());
      clearTimeout(modules);
      window.removeEventListener(OUTPUT, output);
    };
  }, [dock, dialogs, workspace.root]);

  const choose = (choice: number | null) => {
    if (pick) void invoke("plugin_pick_answer", { id: pick.id, choice });
    asked.current = null;
    setPick(null);
  };

  return (
    <>
      {pick && (
        <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/30 pt-24" onMouseDown={() => choose(null)}>
          <div role="dialog" aria-label={pick.title} className="flex max-h-[60vh] w-[min(480px,90vw)] flex-col rounded-[14px] border border-border bg-surface-raised p-2 shadow-[var(--shadow-float)]"
            onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => e.key === "Escape" && choose(null)}>
            <p className="px-2 py-1.5 text-[13px]">{pick.title} <span className="text-text-muted">· {pick.plugin}</span></p>
            <div className="min-h-0 overflow-auto">
              {pick.items.map((item, i) => (
                <button key={i} type="button" autoFocus={i === 0} className="block w-full rounded-md px-2 py-1 text-left text-[13px] hover:bg-surface-hover focus:bg-surface-hover" onClick={() => choose(i)}>{item}</button>
              ))}
            </div>
            <Button size="sm" variant="ghost" onClick={() => choose(null)}>{tr("pluginHost.cancel")}</Button>
          </div>
        </div>
      )}
      <div className="pointer-events-none fixed bottom-10 right-3 z-40 flex w-72 flex-col gap-2" aria-live="polite">
        {notices.map((n) => (
          <div key={n.id} className="selectable pointer-events-auto rounded-md border border-border bg-surface-raised px-3 py-2 text-xs shadow-[var(--shadow-float)]">
            <span className="text-text-muted">{n.plugin} · </span>{n.message}
          </div>
        ))}
      </div>
    </>
  );
}
