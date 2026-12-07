import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { PanelHeading } from "../dock/PanelHeading";
import { useContextMenu } from "@coresys/cscl-ui";
import { copyText, useFail } from "../lib/clipboard";
import { CallStackPanel } from "./CallStackPanel";
import { VariablesPanel } from "./VariablesPanel";
import { clearConsole, current, evaluate, useDebug } from "./session";
import { Copy, Eraser } from "lucide-react";
import { tr } from "../lib/i18n.ts";

const COLOR: Record<string, string> = { stderr: "text-danger", console: "text-text-muted", input: "text-text-muted", result: "text-[var(--absinthe-syntax-string)]", important: "text-accent-2" };

/** « Console de débogage » (bottom panel): what the program and the adapter print, and an expression line evaluated in
 * the chosen frame. */
export function DebugConsole(props: IDockviewPanelProps) {
  const v = useDebug();
  const menu = useContextMenu();
  const fail = useFail();
  const [line, setLine] = useState("");
  const body = useRef<HTMLPreElement>(null);
  const atEnd = useRef(true);
  const follow = () => { if (atEnd.current && body.current) body.current.scrollTop = body.current.scrollHeight; };
  useLayoutEffect(follow, [v.console]);
  useEffect(() => {
    const d = props.api.onDidVisibilityChange((e) => e.isVisible && requestAnimationFrame(follow));
    return () => d.dispose();
  }, [props.api]);
  const text = v.console.map((o) => o.output).join("");
  const session = current(v);

  const onMenu = (e: React.MouseEvent) => {
    const sel = window.getSelection();
    const selected = sel && body.current?.contains(sel.anchorNode) ? sel.toString() : "";
    menu.open(e, [
      { type: "item", icon: Copy, key: "sel", label: tr("debugConsole.copy_selection"), disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", icon: Copy, key: "all", label: tr("debugConsole.copy_the_whole_console"), disabled: !text, onSelect: () => void copyText(text, fail) },
      { type: "item", icon: Eraser, key: "clear", label: tr("debugConsole.clear_console"), disabled: !text, onSelect: clearConsole },
    ]);
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <pre
        ref={body}
        onContextMenu={onMenu}
        onScroll={(e) => { const el = e.currentTarget; if (el.clientHeight) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 4; }}
        className="selectable min-h-0 flex-1 overflow-auto whitespace-pre-wrap break-words px-4 py-2.5 font-mono text-[12px] leading-[19px] text-text"
      >
        {v.console.length
          ? v.console.map((o, i) => <span key={i} className={COLOR[o.category ?? ""] ?? ""}>{o.output}</span>)
          : <span className="text-text-muted">{tr("debugConsole.nothing_yet_the_debugged_program")}</span>}
      </pre>
      <form
        className="flex h-9 shrink-0 items-center gap-2 border-t border-border px-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (!line.trim()) return;
          void evaluate(line.trim());
          setLine("");
        }}
      >
        <span className="font-mono text-[12px] text-text-muted">›</span>
        <input
          aria-label={tr("debugConsole.evaluate_an_expression")}
          value={line}
          disabled={!session}
          onChange={(e) => setLine(e.target.value)}
          placeholder={session ? (v.frame ? tr("debugConsole.evaluate_in", { name: v.frame.name }) : tr("debugConsole.evaluate_an_expression")) : tr("debugConsole.no_debug_session")}
          className="selectable min-w-0 flex-1 bg-transparent font-mono text-[12px] text-text outline-none placeholder:text-text-muted disabled:opacity-60"
        />
      </form>
      {menu.element}
    </div>
  );
}

const heading = "flex h-9 shrink-0 items-center px-3.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted";

/** « Débogage » (side panel, next to the explorer): the call stack above the variables, as the stopped session shows them. */
export function DebugPanel(props: IDockviewPanelProps) {
  const v = useDebug();
  const session = current(v);
  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className={heading}>
        <span className="flex-1 truncate">{tr("debugConsole.call_stack")}</span>
        {session && <span className="normal-case tracking-normal">{v.active != null ? tr("debugConsole.stopped") : tr("debugConsole.running")}</span>}
      </PanelHeading>
      <div className="flex max-h-[40%] min-h-[96px] flex-col">
        <CallStackPanel />
      </div>
      <div className={`${heading} border-t border-border`}>Variables</div>
      <VariablesPanel />
    </div>
  );
}
