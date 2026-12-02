import { useEffect, useRef } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import type { PanelInfo } from "../dock/types";
import { serialWriter } from "../lib/serialWriter";
import { xtermTheme } from "./xtermTheme";

/** Rendered bytes are acknowledged to the core in batches (flow control, ADR 0005). */
const ACK_BATCH = 64 * 1024;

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

    let unacked = 0;
    const ack = (n: number) => {
      unacked += n;
      if (unacked >= ACK_BATCH) {
        void invoke("ack_terminal", { id: termId, bytes: unacked });
        unacked = 0;
      }
    };
    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = (buf) => {
      const data = new Uint8Array(buf);
      // An exception here would wedge Tauri's channel forever: never let one escape.
      try {
        term.write(data, () => ack(data.byteLength));
      } catch (e) {
        console.error("terminal output dropped", e);
        ack(data.byteLength);
      }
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

  return <div ref={host} className="h-full w-full bg-surface py-2 pl-3.5 pr-2" />;
}
