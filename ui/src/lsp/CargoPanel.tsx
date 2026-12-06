import { useEffect, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { CircleCheck, CircleX, Copy, Eraser, FlaskConical, Hammer, LoaderCircle, OctagonX, Paperclip, RotateCw, Square, TextAlignStart, type LucideIcon } from "lucide-react";
import { useContextMenu } from "@coresys/cscl-ui";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { core, onCore, type CargoRun } from "../lib/core";
import { copyText, useFail, type Fail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { xtermTheme } from "../terminal/xtermTheme";
import { appendNew } from "./OutputPanel";
import { blockedLabel, RESTRICTED, useRestricted } from "../project/projectStore";

/** Like the core's copy of the output (256 KiB). */
const CAP = 256 * 1024;
const ANSI = /\x1b\[[0-9;?]*[A-Za-z]/g;
const HIDE_CURSOR = "\x1b[?25l";

const plural = (n: number, one: string, many: string) => `${n} ${n > 1 ? many : one}`;

/** `Ctrl+F9`, « Compiler avec Cargo » and « Valider » (`check`): a command already running shows in the panel; any
 * other failure goes to `fail`. */
export const buildWithCargo = (windowLabel: string, fail: Fail, command: "build" | "check" = "build") =>
  void core.cargoRun(windowLabel, command).catch((e) => { if (!String(e).includes("déjà en cours")) fail(e); });

/** « Cargo » (bottom panel, jet-01): the project's build, check or clippy as cargo prints it (read-only terminal, colours
 * kept), its tool bar, and its result. Diagnostics go to « Problèmes »; tests and formatting run in a terminal. */
export function CargoPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace, dock } = useWorkbench();
  const host = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const output = useRef(""); // what the view shows, for « Copier toute la sortie »
  const [run, setRun] = useState<CargoRun | null>(null);
  const menu = useContextMenu();
  const fail = useFail();
  const shortcut = useShortcutLabel();
  const running = run?.success === null;
  const blocked = useRestricted();

  useEffect(() => {
    if (!host.current) return;
    const css = getComputedStyle(document.documentElement);
    // jet-01's bottom panel: 12 px mono on 19 px lines (xterm multiplies the font's own cell height, ~13.85 px here),
    // cargo's bold words (« Compiling ») at weight 500.
    const term = new Terminal({
      fontFamily: css.getPropertyValue("--font-mono").trim() || "monospace", fontSize: 12, lineHeight: 1.375, fontWeightBold: "500",
      theme: xtermTheme(), scrollback: 5000, disableStdin: true, convertEol: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host.current);
    fit.fit();
    term.write(HIDE_CURSOR);
    termRef.current = term;
    const write = (text: string) => {
      output.current = (output.current + text).slice(-CAP);
      term.write(text);
    };
    let shown = -1; // id of the run on screen
    const show = (r: CargoRun) => {
      if (r.id < shown) return; // an older run's end, emitted after the next one started
      if (r.id !== shown) {
        shown = r.id;
        term.reset();
        term.write(HIDE_CURSOR);
        output.current = "";
      }
      setRun(r);
    };

    let alive = true;
    type Ev = { run: CargoRun } | { text: string };
    let early: Ev[] | null = []; // events received before the state itself
    const off = onCore(windowLabel, (e) => {
      if ((e.type !== "cargoRun" && e.type !== "cargoOutput") || e.workspace !== workspace.id) return;
      const ev: Ev = e.type === "cargoRun" ? { run: e.run } : { text: e.text };
      if (early) early.push(ev);
      else if ("run" in ev) show(ev.run);
      else write(ev.text);
    });
    void off.then(() => core.cargoState(windowLabel)).then((state) => {
      if (!alive) return;
      if (state) show(state.run);
      let text = state?.output ?? "";
      for (const ev of early!) {
        if ("run" in ev) {
          if (ev.run.id !== shown) text = ""; // a newer run: the state's output is gone
          show(ev.run);
        } else text = appendNew(text, ev.text); // the state may already hold it
      }
      write(text);
      early = null;
    }, () => {});

    const ro = new ResizeObserver(() => fit.fit());
    ro.observe(host.current);
    const mo = new MutationObserver(() => { term.options.theme = xtermTheme(); });
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const visible = props.api.onDidVisibilityChange((e) => e.isVisible && requestAnimationFrame(() => fit.fit()));
    return () => {
      alive = false;
      void off.then((f) => f());
      ro.disconnect(); mo.disconnect(); visible.dispose(); term.dispose(); termRef.current = null;
    };
  }, [windowLabel, workspace.id, props.api]);

  const cargo = (command: "build" | "clippy") => void core.cargoRun(windowLabel, command).catch(fail);
  const inTerminal = (args: string[]) => void core.cargoTerminal(windowLabel, args).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
  const stop = () => void core.cargoStop(windowLabel).catch(fail);
  const last = run?.command.split(" ")[1] as "build" | "check" | "clippy" | undefined;

  const onContextMenu = (e: React.MouseEvent) => {
    const term = termRef.current;
    if (!term) return;
    const selected = term.getSelection();
    // Without colours, and without cargo's progress bar (lines it rewrote after a carriage return).
    const all = output.current.replace(ANSI, "").split("\n").map((l) => l.slice(l.lastIndexOf("\r") + 1)).join("\n");
    menu.open(e, [
      { type: "item", icon: Copy, key: "sel", label: "Copier la sélection", disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", icon: Copy, key: "all", label: "Copier toute la sortie", disabled: !all.trim(), onSelect: () => void copyText(all, fail) },
      { type: "item", icon: Eraser, key: "clear", label: "Effacer l’affichage", disabled: !all, onSelect: () => { term.clear(); term.write("\x1b[2J\x1b[H"); output.current = ""; } },
      { type: "separator", key: "s" },
      {
        type: "item", icon: RotateCw, key: "again", disabled: !last || running || blocked,
        label: blockedLabel(last ? `Relancer « ${run!.command} »` : "Relancer la dernière commande", blocked), shortcut: last === "build" ? shortcut("cargoBuild") : undefined,
        onSelect: () => last && void core.cargoRun(windowLabel, last).catch(fail),
      },
      { type: "item", icon: OctagonX, key: "stop", label: "Arrêter", disabled: !running, onSelect: stop },
    ]);
  };

  // `blocked`: restricted mode. Shown, inert, and its tooltip says why (a `disabled` button gets no hover).
  const tool = (label: string, tip: string, Icon: LucideIcon, onClick: () => void, opts: { shortcut?: string; disabled?: boolean; blocked?: boolean } = {}) => (
    <Tooltip label={opts.blocked ? RESTRICTED : tip} shortcut={opts.shortcut} side="bottom">
      <button
        type="button"
        aria-label={tip}
        aria-disabled={opts.blocked || undefined}
        disabled={opts.disabled}
        onClick={opts.blocked ? undefined : onClick}
        className={`flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted disabled:pointer-events-none disabled:opacity-40 ${opts.blocked ? "cursor-default opacity-40" : "hover:bg-surface-hover hover:text-text"}`}
      >
        {/* A narrow panel keeps the icons (the tooltip names them). */}
        <Icon size={14} strokeWidth={1.75} /><span className="hidden @[34rem]:inline">{label}</span>
      </button>
    </Tooltip>
  );

  const counts = run && [run.errors && plural(run.errors, "erreur", "erreurs"), run.warnings && plural(run.warnings, "avertissement", "avertissements")].filter(Boolean).join(" · ");
  return (
    <div className="flex h-full flex-col bg-surface">
      <div className="@container flex h-9 shrink-0 items-center gap-1 pl-2 pr-2.5">
        {tool("Compiler", "Compiler (cargo build)", Hammer, () => cargo("build"), { shortcut: shortcut("cargoBuild"), disabled: running, blocked })}
        {tool("Clippy", "Analyser avec Clippy (cargo clippy)", Paperclip, () => cargo("clippy"), { disabled: running, blocked })}
        {tool("Tester", "Lancer les tests dans un terminal (cargo test)", FlaskConical, () => inTerminal(["test"]), { blocked })}
        {tool("Formater", "Formater le code (cargo fmt)", TextAlignStart, () => inTerminal(["fmt"]), { blocked })}
        {tool("Arrêter", "Arrêter la commande en cours", Square, stop, { disabled: !running })}
        <span className="flex-1" />
        {run && (
          <span className="flex min-w-0 items-center gap-1.5 whitespace-nowrap text-[11.5px] text-text-muted">
            {running
              ? <LoaderCircle size={14} strokeWidth={1.75} className="shrink-0 animate-spin" />
              : run.success
                ? <CircleCheck size={14} strokeWidth={1.75} className="shrink-0 text-accent" />
                : <CircleX size={14} strokeWidth={1.75} className="shrink-0 text-danger" />}
            <span className="font-mono text-[11px] text-text">{run.command}</span>
            <span className="truncate">{running ? "en cours…" : run.success ? "terminé" : "échec"}{counts ? ` · ${counts}` : ""}</span>
          </span>
        )}
      </div>
      <div ref={host} className="selectable min-h-0 flex-1 px-4 pb-2.5" onContextMenu={onContextMenu} />
      {menu.element}
    </div>
  );
}
