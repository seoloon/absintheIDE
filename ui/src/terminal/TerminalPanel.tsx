import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { Terminal, type IMarker } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import type { PanelInfo } from "../dock/types";
import { closePanelSafely } from "../dock/closePanel";
import { core, onCore, type TermSuggestion } from "../lib/core";
import { copyText, pasteText, useFail } from "../lib/clipboard";
import { serialWriter } from "../lib/serialWriter";
import { settings, subscribeSettings, updateSettings } from "../lib/settings";
import { useWorkbench } from "../workbench/context";
import { isMac, matchShortcut } from "../workbench/keymap";
import { useShortcutLabel } from "../workbench/shortcuts";
import { xtermTheme } from "./xtermTheme";
import { acceptText, extending, InputGate, menuAction, opensMenu } from "./suggest";
import { Suggestions, type MenuPlace } from "./Suggestions";
import { ClipboardPaste, Copy, Eraser, SquareTerminal, TextSelect, X } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** Rendered bytes are acknowledged to the core in batches (flow control, ADR 0005). */
const ACK_BATCH = 64 * 1024;
/** From the key that opens or refreshes the menu, before the suggestions are asked for (and once its echo is drawn):
 * the plan's anti-rebond, measured within the « frappe → menu < 50 ms p95 » budget (release build, see the Task 12
 * report). */
const DEBOUNCE_MS = 30;
/** The menu's height at most (`Suggestions`), to choose above or below the cursor. */
const MENU_HEIGHT = 240;

/** `manual`: opened with Ctrl+Espace (fuzzy matches kept), else by typing (only what extends the word). */
interface Menu { items: TermSuggestion[]; word: string; selected: number; place: MenuPlace; manual: boolean }

/** Each terminal panel's « Afficher les suggestions » (by panel id): the command of the palette runs the active one's. */
export const terminalSuggestions = new Map<string, () => void>();

export function TerminalPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const host = useRef<HTMLDivElement>(null);
  const kind = props.params.info.kind;
  const termId = kind.type === "terminal" ? kind.termId : -1;
  const termRef = useRef<Terminal | null>(null);
  /** Where the typed input starts (the shell's `B` mark): the terminal's suggestions read the line from there. */
  const inputStart = useRef<{ marker: IMarker; x: number } | null>(null);
  const gate = useRef(new InputGate());
  const [menu, setMenuState] = useState<Menu | null>(null);
  const menuRef = useRef<Menu | null>(null);
  const setMenu = (m: Menu | null) => { menuRef.current = m; setMenuState(m); };
  /** The suggestions' actions, for the menus and the list (defined with the terminal). */
  const actions = useRef<{ show: () => void; accept: (i: number) => void }>({ show: () => {}, accept: () => {} });
  const enabled = useSyncExternalStore(subscribeSettings, settings).terminalSuggestions;
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;
  const { windowLabel, dock } = useWorkbench();
  const contextMenu = useContextMenu();
  const dialogs = useDialogs();
  const shortcut = useShortcutLabel();
  const fail = useFail();

  useEffect(() => { if (!enabled) setMenu(null); }, [enabled]);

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

    // ---- Suggestions (conception phase 3 §7): asked for only while the shell waits for input ----
    const g = gate.current;
    /** The suggestion to accept once the menu is up to date (Tab or Enter pressed while a key was on its way); any
     * other key, a close, or the next query drops it: never typed later, unasked. */
    let acceptWhenFresh: string | null = null;
    const close = () => { acceptWhenFresh = null; if (menuRef.current) setMenu(null); };
    // The state at mount, unless an event already said newer.
    let heard = false;
    const offShell = onCore(windowLabel, (e) => {
      if (e.type !== "terminalShell" || e.term !== termId) return;
      heard = true;
      g.onCore(e.state);
      if (!g.input) close();
    });
    void core.terminalState(termId).then((s) => { if (!heard) g.onCore(s); }, () => {});

    /** The input typed so far, from the `B` mark to the cursor (what PSReadLine greys after it is not read); `null`
     * when it cannot be read (a continuation line, the mark scrolled away). */
    const readLine = (): string | null => {
      const start = inputStart.current;
      if (!start || start.marker.isDisposed || start.marker.line < 0) return null;
      const buf = term.buffer.active;
      const row = buf.baseY + buf.cursorY;
      if (row < start.marker.line) return null;
      let text = "";
      for (let r = start.marker.line; r <= row; r++) {
        const line = buf.getLine(r);
        if (!line || (r > start.marker.line && !line.isWrapped)) return null;
        text += line.translateToString(false, r === start.marker.line ? start.x : 0, r === row ? buf.cursorX : undefined);
      }
      return text;
    };
    /** Above the word being typed (below when there is no room), in the panel's box. */
    const placeAt = (word: string): MenuPlace => {
      const box = host.current!.parentElement!.getBoundingClientRect();
      const screen = host.current!.querySelector(".xterm-screen")?.getBoundingClientRect();
      const buf = term.buffer.active;
      if (!screen) return { left: 0, top: 0 };
      const cellW = screen.width / term.cols, cellH = screen.height / term.rows;
      const y = screen.top - box.top + (buf.baseY + buf.cursorY - buf.viewportY) * cellH;
      const left = Math.max(0, Math.min(screen.left - box.left + (buf.cursorX - [...word].length) * cellW - 9, box.width - 230));
      return y > MENU_HEIGHT ? { left, bottom: box.height - y + 2 } : { left, top: y + cellH + 2 };
    };
    let asked = 0;
    // Typed keys and accepted suggestions, in one ordered queue; the core types an accept only while the shell
    // still waits for input.
    const write = serialWriter((data, accepted) => accepted ? core.termAccept(termId, data) : invoke("write_terminal", { id: termId, data }));
    const accept = (m: Menu, item: TermSuggestion) => {
      setMenu(null);
      acceptWhenFresh = null;
      const data = acceptText(m.word, item.insert);
      if (data && g.input) write(data, true);
    };
    const query = async (manual = menuRef.current?.manual ?? false) => {
      const pick = acceptWhenFresh;
      acceptWhenFresh = null;
      if (!g.input || !enabledRef.current) return close();
      const line = readLine();
      if (line === null) return close();
      const n = ++asked;
      const res = await core.termComplete(windowLabel, termId, line, [...line].length).catch(() => null);
      if (n !== asked) return;
      const items = manual ? res?.items ?? [] : extending(res?.items ?? [], res?.text ?? "");
      if (!items.length || !g.input || !enabledRef.current) return close();
      const m: Menu = { items, word: res!.word, selected: 0, place: placeAt(res!.word), manual };
      const chosen = pick === null ? -1 : items.findIndex((s) => s.label === pick);
      if (pick !== null) return chosen >= 0 ? accept(m, items[chosen]) : close();
      setMenu(m);
    };
    // A key reached the shell: ask DEBOUNCE_MS after it, once its echo is drawn too (the line is read from the
    // screen): the window starts at the key, the echo overlaps it, later output does not push it back.
    let want = false, echoed = false, waited = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const due = () => {
      if (want && echoed && waited) {
        want = false;
        void query();
      }
    };
    const parsed = term.onWriteParsed(() => {
      if (!want) return;
      echoed = true;
      due();
    });
    const input = term.onData((data) => {
      acceptWhenFresh = null; // a key after Tab: that accept is not wanted any more
      // Enter runs the line: no menu, no key taken, until the shell's next prompt (even if it never says `C`).
      if (data.includes("\r")) {
        g.onEnter();
        want = false;
        close();
      } else if (data.startsWith("\x1b") || (data.length === 1 && data < " ")) {
        want = false;
        close(); // cursor keys, Ctrl+C…
      } else if (menuRef.current || (opensMenu(data) && g.input && enabledRef.current)) {
        [want, echoed, waited] = [true, false, false];
        clearTimeout(timer);
        timer = setTimeout(() => { waited = true; due(); }, DEBOUNCE_MS);
      }
      write(data);
    });
    // Keys are taken only while the menu is open (and Ctrl+Espace while the shell waits for input).
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      const m = menuRef.current;
      const action = menuAction(e.key, Boolean(m) && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey);
      if (m && action) {
        // Enter on what is already typed: the line runs.
        if (e.key === "Enter" && !want && acceptText(m.word, m.items[m.selected].insert) === "") {
          setMenu(null);
          return true;
        }
        e.preventDefault();
        if (action === "close") setMenu(null);
        else if (action === "up" || action === "down") {
          const step = action === "up" ? -1 : 1;
          setMenu({ ...m, selected: (m.selected + step + m.items.length) % m.items.length });
        } else if (want) {
          acceptWhenFresh = m.items[m.selected].label; // a key is on its way: once the menu follows it
        } else accept(m, m.items[m.selected]);
        return false;
      }
      if (matchShortcut(e, isMac, "terminal") === "terminalSuggest" && enabledRef.current && g.input) {
        e.preventDefault();
        void query(true);
        return false;
      }
      return true;
    });
    const blur = () => close();
    term.textarea?.addEventListener("blur", blur);
    const scrolled = term.onScroll(() => close());
    actions.current = {
      show: () => { term.focus(); void query(true); },
      accept: (i) => { const m = menuRef.current; if (m) accept(m, m.items[i]); },
    };
    terminalSuggestions.set(props.api.id, () => actions.current.show());

    const resize = () => {
      fit.fit();
      void invoke("resize_terminal", { id: termId, cols: term.cols, rows: term.rows });
      close();
    };
    const ro = new ResizeObserver(resize);
    ro.observe(host.current);
    // Follow light/dark switches (cscl-ui toggles data-theme on <html>).
    const mo = new MutationObserver(() => { term.options.theme = xtermTheme(); });
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    return () => {
      ro.disconnect(); mo.disconnect(); input.dispose(); parsed.dispose(); scrolled.dispose(); clearTimeout(timer);
      term.textarea?.removeEventListener("blur", blur);
      void offShell.then((f) => f());
      marks.forEach((m) => m.dispose()); channel.onmessage = () => {}; term.dispose(); termRef.current = null; inputStart.current = null;
      setMenu(null);
      terminalSuggestions.delete(props.api.id);
    };
  }, [termId, windowLabel]);

  // Ctrl+C, Ctrl+V and Ctrl+W belong to the shell here: no shortcut shown for them.
  const onContextMenu = (e: React.MouseEvent) => {
    const term = termRef.current;
    if (!term) return;
    const selected = term.getSelection();
    contextMenu.open(e, [
      { type: "item", icon: Copy, key: "copy", label: tr("terminalPanel.copy"), disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", icon: ClipboardPaste, key: "paste", label: tr("terminalPanel.paste"), onSelect: () => void pasteText((t) => { term.focus(); term.paste(t); }, fail) },
      { type: "item", icon: TextSelect, key: "all", label: tr("terminalPanel.select_all"), onSelect: () => term.selectAll() },
      { type: "item", icon: Eraser, key: "clear", label: tr("terminalPanel.clear"), onSelect: () => term.clear() },
      { type: "separator", key: "s1" },
      { type: "checkbox-item", key: "suggestions", label: "Suggestions", checked: enabled, onSelect: () => void updateSettings({ terminalSuggestions: !enabled }) },
      { type: "item", icon: SquareTerminal, key: "suggest", label: tr("terminalPanel.show_suggestions"), shortcut: shortcut("terminalSuggest"), disabled: !enabled || !gate.current.input, onSelect: () => actions.current.show() },
      { type: "separator", key: "s" },
      { type: "item", icon: SquareTerminal, key: "new", label: tr("terminalPanel.new_terminal"), shortcut: shortcut("newTerminal"), onSelect: () => void core.openTerminal(windowLabel).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail) },
      { type: "item", icon: X, key: "close", label: tr("terminalPanel.close"), onSelect: () => void closePanelSafely(windowLabel, { id: props.api.id, title: props.api.title, close: () => props.api.close() }, dialogs) },
    ]);
  };

  return (
    <div className="relative h-full w-full">
      <div ref={host} className="h-full w-full bg-surface py-2 pl-3.5 pr-2" onContextMenu={onContextMenu} />
      {menu && (
        <Suggestions
          items={menu.items}
          selected={menu.selected}
          place={menu.place}
          onHover={(i) => setMenu({ ...menu, selected: i })}
          onPick={(i) => actions.current.accept(i)}
        />
      )}
      {contextMenu.element}
    </div>
  );
}
