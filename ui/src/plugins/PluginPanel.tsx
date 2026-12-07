import { useEffect, useRef, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { useContextMenu } from "@coresys/cscl-ui";
import { Package } from "lucide-react";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { subscribeSettings, settings } from "../lib/settings";
import { contributions, subscribeContributions } from "./store";
import { TO_PANEL } from "./PluginHost";
import { panelShortcut } from "./contributions";
import { isMac } from "../workbench/keymap";
import { tr } from "../lib/i18n.ts";

const TOKENS = ["--color-bg", "--color-surface", "--color-surface-raised", "--color-surface-hover", "--color-border", "--color-text", "--color-text-muted", "--color-accent", "--color-accent-muted", "--color-danger"];
/** Where the webview serves a plugin's files (`absinthe-plugin://` is `http://absinthe-plugin.localhost` on Windows). */
const base = navigator.userAgent.includes("Windows") ? "http://absinthe-plugin.localhost" : "absinthe-plugin://localhost";

/** A plugin's page, in a frame with an opaque origin: it reaches the IDE only through these messages. */
export function PluginPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const { windowLabel, runShortcut } = useWorkbench();
  const kind = props.params.info.kind;
  const { plugin, panel } = kind.type === "plugin" ? kind : { plugin: "", panel: "" };
  const merged = useSyncExternalStore(subscribeContributions, contributions);
  const theme = useSyncExternalStore(subscribeSettings, settings);
  const frame = useRef<HTMLIFrameElement>(null);
  const menu = useContextMenu();
  const entry = merged.panels.find((p) => p.plugin === plugin && p.item.id === panel)?.item.entry;

  const send = (type: string, value: unknown, id?: number) => frame.current?.contentWindow?.postMessage({ absinthe: 1, type, id, value }, "*");
  const sendTheme = () => {
    const style = getComputedStyle(document.documentElement);
    send("theme", Object.fromEntries(TOKENS.map((t) => [t, style.getPropertyValue(t).trim()])));
  };
  useEffect(() => {
    const timer = setTimeout(sendTheme, 50);
    return () => clearTimeout(timer);
  }, [theme]);

  useEffect(() => {
    const stateKey = `plugin-panel:${plugin}/${panel}`;
    const onMessage = (e: MessageEvent) => {
      // Only this frame, only messages of the kit, never too big.
      if (e.source !== frame.current?.contentWindow || e.data?.absinthe !== 1) return;
      const { type, id, value } = e.data as { type: string; id: number; value: unknown };
      if (JSON.stringify(value ?? null).length > 1 << 20) return;
      if (type === "ready") sendTheme();
      else if (type === "post") void invoke<string | null>("plugin_panel_message", { window: windowLabel, plugin, panel, message: String(value) }).then((r) => send("reply", r, id), () => send("reply", null, id));
      else if (type === "state-get") send("reply", localStorage.getItem(stateKey), id);
      else if (type === "state-set") localStorage.setItem(stateKey, String(value));
      else if (type === "key") {
        const shortcut = document.activeElement === frame.current ? panelShortcut(value, isMac) : null;
        if (shortcut) runShortcut(shortcut);
      } else if (type === "menu") {
        const { items, x, y } = value as { items: unknown[]; x: number; y: number };
        const box = frame.current!.getBoundingClientRect();
        menu.open({ clientX: box.left + Number(x), clientY: box.top + Number(y), preventDefault() {} },
          items.slice(0, 30).map((label, i) => ({ type: "item", icon: Package, key: String(i), label: String(label), onSelect: () => send("reply", i, id) })));
      }
    };
    const fromPlugin = (e: Event) => {
      const d = (e as CustomEvent<{ plugin: string; panel: string; message: string }>).detail;
      if (d.plugin === plugin && d.panel === panel) send("message", d.message);
    };
    window.addEventListener("message", onMessage);
    window.addEventListener(TO_PANEL, fromPlugin);
    return () => {
      window.removeEventListener("message", onMessage);
      window.removeEventListener(TO_PANEL, fromPlugin);
    };
  }, [plugin, panel, windowLabel, menu, runShortcut]);

  if (!entry) return <p className="p-4 text-xs text-text-muted">{tr("pluginPanel.the_panel_of")}{" "}{plugin}{" "}{tr("pluginPanel.is_not_available_plugin_disabled")}</p>;
  return (
    <>
      <iframe ref={frame} title={props.params.info.title} sandbox="allow-scripts" src={`${base}/${plugin}/${entry}`} className="h-full w-full border-0 bg-surface" />
      {menu.element}
    </>
  );
}
