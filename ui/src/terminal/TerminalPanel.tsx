import { useEffect, useRef } from "react";
import { useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { Terminal, type IMarker } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import type { PanelInfo } from "../dock/types";
import { closePanelSafely } from "../dock/closePanel";
import { core } from "../lib/core";
import { copyText, pasteText, useFail } from "../lib/clipboard";
import { serialWriter } from "../lib/serialWriter";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { xtermTheme } from "./xtermTheme";

/** Rendered bytes are acknowledged to the core in batches (flow control, ADR 0005). */
const ACK_BATCH = 64 * 1024;

export function TerminalPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const host = useRef<HTMLDivElement>(null);
  const kind = props.params.info.kind;
  const termId = kind.type === "terminal" ? kind.termId : -1;
  const termRef = useRef<Terminal | null>(null);
  /** Where the typed input starts (the shell's `B` mark): the terminal's suggestions read the line from there. */
  const inputStart = useRef<{ marker: IMarker; x: number } | null>(null);
  const { windowLabel, dock } = useWorkbench();
  const menu = useContextMenu();
  const dialogs = useDialogs();
  const shortcut = useShortcutLabel();
  const fail = useFail();

  useEffect(() => {
    if (!host.current) return;
    const css = getComputedStyle(document.documentElement);
    const term = new Terminal({ fontFamily: css.getPropertyValue("--font-mono").trim() || "monospace", fontSize: 13, theme: xtermTheme(), scrollback: 5000 });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host.current);
    fit.fit();
    termRef.current = term;
    // OSC 133 / 633 `B` (shell integration, conception phase 3 §7): the prompt ends here.
    const onMark = (data: string) => {
      if (data === "B" || data.startsWith("B;")) {
        inputStart.current?.marker.dispose();
        const marker = term.registerMarker(0);
        inputStart.current = marker ? { marker, x: term.buffer.active.cursorX } : null;
      }
      return false;
    };
    const marks = [term.parser.registerOscHandler(133, onMark), term.parser.registerOscHandler(633, onMark)];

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

    return () => { ro.disconnect(); mo.disconnect(); input.dispose(); marks.forEach((m) => m.dispose()); channel.onmessage = () => {}; term.dispose(); termRef.current = null; inputStart.current = null; };
  }, [termId]);

  // Ctrl+C, Ctrl+V and Ctrl+W belong to the shell here: no shortcut shown for them.
  const onContextMenu = (e: React.MouseEvent) => {
    const term = termRef.current;
    if (!term) return;
    const selected = term.getSelection();
    menu.open(e, [
      { type: "item", key: "copy", label: "Copier", disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", key: "paste", label: "Coller", onSelect: () => void pasteText((t) => { term.focus(); term.paste(t); }, fail) },
      { type: "item", key: "all", label: "Tout sélectionner", onSelect: () => term.selectAll() },
      { type: "item", key: "clear", label: "Effacer", onSelect: () => term.clear() },
      { type: "separator", key: "s" },
      { type: "item", key: "new", label: "Nouveau terminal", shortcut: shortcut("newTerminal"), onSelect: () => void core.openTerminal(windowLabel).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail) },
      { type: "item", key: "close", label: "Fermer", onSelect: () => void closePanelSafely(windowLabel, { id: props.api.id, title: props.api.title, close: () => props.api.close() }, dialogs) },
    ]);
  };

  return (
    <>
      <div ref={host} className="h-full w-full bg-surface py-2 pl-3.5 pr-2" onContextMenu={onContextMenu} />
      {menu.element}
    </>
  );
}
