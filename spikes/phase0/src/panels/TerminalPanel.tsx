import { useEffect, useRef } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import type { PanelInfo } from "../dock/types";
import { xtermTheme } from "./xtermTheme";
import { serialWriter } from "../lib/serialWriter";

export function TerminalPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const host = useRef<HTMLDivElement>(null);
  const kind = props.params.info.kind;
  const termId = kind.type === "terminal" ? kind.termId : -1;

  useEffect(() => {
    if (!host.current) return;
    const css = getComputedStyle(document.documentElement);
    const term = new Terminal({ fontFamily: css.getPropertyValue("--font-mono").trim() || "monospace", fontSize: 13, theme: xtermTheme(), scrollback: 5000 });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host.current);
    fit.fit();

    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = (buf) => {
      // xterm throws once ~50 MB are pending; an exception here would wedge Tauri's Channel forever.
      // shortcut: excess output is dropped; Phase 1 needs real flow control (xterm ack -> PTY pause).
      try { term.write(new Uint8Array(buf)); } catch (e) { console.error("terminal output dropped", e); }
    };
    void invoke("attach_terminal", { id: termId, onData: channel });
    const write = serialWriter((data) => invoke("write_terminal", { id: termId, data }));
    const input = term.onData(write);

    const resize = () => {
      fit.fit();
      void invoke("resize_terminal", { id: termId, cols: term.cols, rows: term.rows });
    };
    const ro = new ResizeObserver(resize);
    ro.observe(host.current);
    // Follow light/dark switches (cscl-ui toggles data-theme on <html>).
    const mo = new MutationObserver(() => { term.options.theme = xtermTheme(); });
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    return () => { ro.disconnect(); mo.disconnect(); input.dispose(); channel.onmessage = () => {}; term.dispose(); };
  }, [termId]);

  return <div ref={host} className="h-full w-full bg-surface p-1" />;
}
