import { useEffect, useRef, type ReactNode } from "react";
import { ArrowDownToDot, ArrowUpFromDot, BugIcon, ChevronDown, FilePlus, LoaderCircle, Pause, PenLine, Play, Redo2, RefreshCw, Save, Square } from "lucide-react";
import { DropdownMenu, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import type { DockviewApi } from "dockview-react";
import { Tooltip } from "../lib/Tooltip";
import { core, type CargoTarget, type DebugCommand, type DebugProposal } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { baseName } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { keepsShiftF10, type ShortcutId } from "../workbench/keymap";
import { bindShortcuts } from "../workbench/shortcuts";
import { chooseConfig, current, debugView, pause, refreshDebug, setBusy, startConfig, step, stopCurrent, useDebug } from "./session";
import { agentTurnAt } from "../agents/agentsStore";
import { blockedLabel, restricted, RESTRICTED, useProject } from "../project/projectStore";
import { resolveChoice, runItems } from "../project/runConfigs";
import { choiceEntries, runTooltip, useRunActions } from "../project/RunWidget";
import { tr } from "../lib/i18n.ts";

/** Files js-debug runs with Node (a script of the project, debugged without writing a configuration by hand). */
export const nodeScript = (path: string) => /\.(m|c)?(j|t)s$/i.test(path);

/** The file of the window's active editor, if any. */
export function activeEditorPath(dock: DockviewApi | null): string | null {
  const kind = (dock?.activePanel?.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind;
  return kind?.type === "editor" ? kind.path ?? null : null;
}

/** A start, a proposal or a dialog of this window is under way: F5 and the buttons do not start a second one. */
let inFlight = false;
async function once(run: () => Promise<unknown>) {
  if (inFlight) return;
  inFlight = true;
  try {
    await run();
  } finally {
    inFlight = false;
  }
}

const pre = "selectable max-h-60 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";

/** What a configuration runs, as the core resolved it (one line per part). */
function commandText(c: DebugCommand): string {
  const quote = (w: string) => (/\s/.test(w) ? `"${w}"` : w);
  return [
    `type       ${c.kind} (${c.request})`,
    c.runtime.length ? tr("debugToolbar.executable", { value: c.runtime.map(quote).join(" ") }) : "",
    c.program.length ? tr("run.program_line", { program: c.program.map(quote).join(" ") }) : "",
    c.cwd ? tr("run.folder_line", { cwd: c.cwd }) : "",
    c.env.length ? `env        ${c.env.map(quote).join(" ")}` : "",
    ...c.other.map((o) => `option     ${o}`),
  ].filter(Boolean).join("\n");
}

/** Everything that starts, drives and stops debugging, for the toolbar, the shortcuts and the editors' menus. */
export function useDebugActions() {
  const { windowLabel, dock, showPanel } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const show = () => { showPanel("debugConsole"); showPanel("debug"); };

  /** Starts `name`. A configuration of `.absinthe/launch.toml` not allowed in this project yet (a cloned repository's,
   * or changed since) first shows what it runs; once allowed, it starts without asking until it changes. */
  const start = async (name: string, noDebug: boolean) => {
    let r = await startConfig(windowLabel, name, noDebug);
    if (r.kind === "approve") {
      const ok = await dialogs.confirm({
        title: tr("debugToolbar.allow_to_run", { name }),
        body: (
          <div className="flex flex-col gap-2">
            <span>{tr("debugToolbar.this_configuration_of_absinthe_launch")}</span>
            <pre className={pre}>{commandText(r.command)}</pre>
            <span className="text-text-muted">{tr("debugToolbar.it_will_be_asked_again")}</span>
          </div>
        ),
        confirmLabel: noDebug ? tr("debugToolbar.allow_and_run") : tr("debugToolbar.allow_and_debug"),
        destructive: false,
      });
      if (ok !== true) return;
      await core.debugApprove(windowLabel, r.hash);
      r = await startConfig(windowLabel, name, noDebug);
      if (r.kind !== "started") return;
    }
    show();
  };

  /** Asks before writing `.absinthe/launch.toml` (its exact new text), then starts the configuration. A configuration
   * of that name already there goes through `start`'s own check. */
  const confirmAndStart = async (p: DebugProposal, noDebug: boolean) => {
    if (!p.exists) {
      const ok = await dialogs.confirm({
        title: p.creates ? tr("debugToolbar.create_absinthe_launch_toml") : tr("debugToolbar.add_this_configuration_to_absinthe"),
        body: (
          <div className="flex flex-col gap-2">
            <span>{p.creates ? tr("debugToolbar.this_file_will_be_created") : tr("debugToolbar.these_lines_will_be_added")}</span>
            <pre className={pre}>{p.text}</pre>
          </div>
        ),
        confirmLabel: noDebug ? tr("debugToolbar.write_and_run") : tr("debugToolbar.write_and_debug"),
        destructive: false,
      });
      if (ok !== true) return;
      await core.debugAddConfiguration(windowLabel, p.config);
      await refreshDebug(windowLabel);
    }
    await start(p.config.name, noDebug);
  };

  const debugFile = (path: string, noDebug = false) =>
    restricted() ? void fail(RESTRICTED) : void once(() => core.debugPropose(windowLabel, { path }).then((p) => confirmAndStart(p, noDebug))).catch(fail);

  /** « Déboguer » of a rust-analyzer runnable: built as the project's Cargo run (its panel shows it, ■ stops it), then
   * its configuration. */
  const debugCargo = (target: CargoTarget) => {
    if (restricted()) return void fail(RESTRICTED);
    showPanel("cargo");
    setBusy(tr("debugToolbar.compiling"));
    void once(() => core.debugPropose(windowLabel, { cargo: target })
      .finally(() => setBusy(null))
      .then((p) => confirmAndStart(p, false)))
      .catch((e) => dialogs.confirm({
        title: tr("debugToolbar.cannot_debug"),
        body: <pre className="selectable max-h-72 overflow-auto whitespace-pre-wrap break-words font-mono text-[12px] text-text">{String(e)}</pre>,
        confirmLabel: tr("debugToolbar.close"),
        destructive: false,
      }));
  };

  /** `F5`: continue a stopped program; else start the chosen configuration (or one for the open script). */
  const debugOrContinue = (noDebug = false) => {
    const v = debugView();
    if (!noDebug && v.active != null) return void step("continue").catch(fail);
    if (v.sessions.length || v.busy || inFlight) return;
    // Restricted mode: a session started before goes on (above), no new one.
    if (restricted()) return void fail(RESTRICTED);
    if (v.chosen) return void once(() => start(v.chosen!, noDebug)).catch(fail);
    const path = activeEditorPath(dock);
    if (path && nodeScript(path)) return debugFile(path, noDebug);
    void once(() => dialogs.confirm({
      title: tr("debugToolbar.no_debug_configuration"),
      body: v.configError ?? tr("debugToolbar.open_a_node_script_js"),
      confirmLabel: tr("debugToolbar.close"),
      destructive: false,
    }));
  };

  return {
    debugOrContinue,
    debugFile,
    debugCargo,
    step: (command: "next" | "stepIn" | "stepOut") => void step(command).catch(fail),
    pause: () => void pause().catch(fail),
    stop: stopCurrent,
  };
}

const iconBtn = "flex size-7 shrink-0 items-center justify-center rounded-md hover:bg-surface-hover disabled:pointer-events-none disabled:opacity-40";

/** The mockup's « Déboguer » insect (jet-01 Main, title bar). */
function Bug({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="8" y="6" width="8" height="14" rx="4" />
      <path d="M19 8l-3 1.5M5 8l3 1.5M19 18l-3-1.5M5 18l3-1.5M20 13h-4M4 13h4M10 3.5l1 2.5M14 3.5l-1 2.5" />
    </svg>
  );
}

/** Title bar run island (jet-01: configuration ▾, ▶ Exécuter, insect Déboguer, ■ Arrêter), one for tasks and debugging:
 * the selector lists detected scripts, `.absinthe/run.toml` and `.absinthe/launch.toml` configurations. ▶ runs the
 * chosen task (`Maj+F10`), or a launch configuration without the debugger (`Ctrl+F5`); the insect debugs (`F5`: the
 * launch configuration chosen, or the one the task links to); ■ stops whatever runs (`Ctrl+F2`, `Maj+F5`). While a
 * session runs, the stepping buttons join it: Continuer `F5`, Pas à pas principal `F10`, Entrer `F11`, Sortir `Maj+F11`. */
export function DebugToolbar({ className }: { className: string }) {
  const { dock, windowLabel } = useWorkbench();
  const v = useDebug();
  const project = useProject();
  const label = useShortcutLabel();
  const actions = useDebugActions();
  const tasks = useRunActions();
  const dialogs = useDialogs();
  const menu = useContextMenu();
  const session = current(v);
  const stopped = v.active != null;
  const script = activeEditorPath(dock);
  const blocked = restricted(project);

  const items = runItems(project.profile, project.runs);
  const launches = v.configs.map((c) => c.name);
  const choice = resolveChoice(project.chosen, items, launches);
  const task = choice?.kind === "task" ? items.find((i) => i.id === choice.id) : undefined;
  const taskRunning = task ? project.tasks.some((t) => t.task === task.id && t.running) : false;
  const anyTask = [...project.tasks].reverse().find((t) => t.running);
  // The debugger's configuration follows the selection (a launch configuration, or the one the task links to).
  const debugName = choice?.kind === "launch" ? choice.name : task?.debug ?? null;
  useEffect(() => {
    if (debugName && debugName !== debugView().chosen) chooseConfig(debugName);
  }, [debugName]);

  /** ▶: the chosen task, or the chosen launch configuration without the debugger. */
  const play = () => (task ? tasks.run(task) : actions.debugOrContinue(true));
  /** The insect: debugs the chosen launch configuration, or the task's; a task without one says how to make one. */
  const bug = () => {
    if (!task || debugName) return actions.debugOrContinue();
    void dialogs.confirm({
      title: tr("debugToolbar.no_linked_debug_configuration"),
      body: tr("debugToolbar.names_no_configuration_of_absinthe", { display: task.display }),
      confirmLabel: tr("debugToolbar.create_a_debug_configuration"),
      destructive: false,
    }).then((ok) => ok === true && createDebug());
  };
  /** « Créer une configuration de débogage » : the open Node script's, else `.absinthe/launch.toml` to write by hand. */
  const createDebug = () => (script && nodeScript(script) ? actions.debugFile(script) : tasks.editFile("launch.toml"));
  /** ■: the debugging session, else the chosen task, else the last task started. */
  const stopTarget = session ? null : taskRunning ? task!.id : anyTask?.task ?? null;
  const stop = () => (session ? actions.stop() : stopTarget && tasks.stop(stopTarget));

  // The debugging and task keys, from anywhere in the window (the workbench already keeps them from the webview: F5
  // reloads). Maj+F10 stays the context menu of lists, trees and fields.
  const fail = useFail();
  const ref = useRef({ actions, play, bug, stop, fail });
  ref.current = { actions, play, bug, stop, fail };
  useEffect(() => bindShortcuts((id, e) => {
    const { actions: a, play, bug, stop, fail } = ref.current;
    if (id === "debugStart") return debugView().sessions.length ? a.debugOrContinue() : bug();
    if (id === "debugRun") a.debugOrContinue(true);
    else if (id === "debugStop") a.stop();
    else if (id === "debugPause") a.pause();
    else if (id === "stepOver") a.step("next");
    else if (id === "stepInto") a.step("stepIn");
    else if (id === "stepOut") a.step("stepOut");
    else if (id === "runTask" && !keepsShiftF10(e.target as HTMLElement | null)) play();
    else if (id === "stopTask") {
      const turn = agentTurnAt(e.target as Element | null);
      if (turn) void core.sessionCancel(turn).catch(fail);
      else stop();
    }
  }), []);

  const items_: MenuEntry[] = [
    ...choiceEntries(items, launches, choice),
    { type: "separator", key: "s" },
    ...(task ? [{ type: "item", icon: Play, key: "run", label: blockedLabel(tr("debugToolbar.run", { display: task.display }), blocked), shortcut: label("runTask"), disabled: blocked, onSelect: () => tasks.run(task) } as MenuEntry] : []),
    { type: "item", icon: Square, key: "stop", label: tr("debugToolbar.stop"), shortcut: label(session ? "debugStop" : "stopTask"), disabled: !session && !stopTarget, onSelect: stop },
    { type: "separator", key: "s2" },
    ...(task && task.source !== "run" ? [{ type: "item", icon: Save, key: "save", label: tr("debugToolbar.save_as_configuration"), onSelect: () => tasks.saveAs(task) } as MenuEntry] : []),
    { type: "item", icon: PenLine, key: "edit", label: tr("debugToolbar.edit_configurations"), onSelect: () => tasks.editFile("run.toml") },
    { type: "item", icon: FilePlus, key: "debug", label: tr("debugToolbar.create_a_debug_configuration_2"), onSelect: createDebug },
    ...(script && nodeScript(script) ? [{ type: "item", icon: BugIcon, key: "file", label: tr("debugToolbar.debug", { value: baseName(script) }), onSelect: () => actions.debugFile(script) } as MenuEntry] : []),
    { type: "item", icon: RefreshCw, key: "reload", label: tr("debugToolbar.reload_absinthe_launch_toml"), onSelect: () => void refreshDebug(windowLabel) },
  ];

  // `blocked`: restricted mode. Shown, inert, and its tooltip says why (a `disabled` button gets no hover).
  const button = (id: ShortcutId, text: ReactNode, aria: string, icon: React.ReactNode, onClick: () => void, opts: { disabled?: boolean; color?: string; blocked?: boolean } = {}) => (
    <Tooltip label={opts.blocked ? RESTRICTED : text} shortcut={label(id)} side="bottom">
      <button type="button" aria-label={aria} aria-disabled={opts.blocked || undefined} onClick={opts.blocked ? undefined : onClick} disabled={opts.disabled} className={`${iconBtn} ${opts.blocked ? "cursor-default text-text-muted opacity-40" : opts.color ?? "text-text-muted hover:text-text"}`}>
        {icon}
      </button>
    </Tooltip>
  );

  const error = project.runError ?? v.configError;
  const name = session ? session.name : task?.display ?? (choice?.kind === "launch" ? choice.name : error ? tr("debugToolbar.unreadable_configuration") : tr("debugToolbar.no_configuration"));
  const hint = error ?? (session ? (stopped ? tr("debugToolbar.session_stopped") : tr("debugToolbar.session_running")) : taskRunning ? tr("debugToolbar.running") : tr("debugToolbar.run_configuration"));
  return (
    <div data-tauri-drag-region="false" className={className} onContextMenu={(e) => menu.open(e, items_)}>
      <DropdownMenu
        items={items_}
        trigger={(open) => (
          <Tooltip label={`${v.busy ?? name} — ${hint}`} side="bottom">
            <button type="button" aria-label={v.busy ?? name} onClick={open} className="flex h-7 min-w-0 max-w-[220px] items-center gap-1.5 rounded-md px-2 text-[12.5px] text-text hover:bg-surface-hover">
              {v.busy ? (
                <LoaderCircle size={14} strokeWidth={1.75} className="shrink-0 animate-spin text-text-muted" />
              ) : session || taskRunning ? (
                <span className={`size-1.5 shrink-0 rounded-full ${stopped ? "bg-accent-2" : "bg-accent"}`} />
              ) : (
                <svg width={14} height={14} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" className="shrink-0 text-[var(--absinthe-syntax-type)]" aria-hidden="true">
                  <rect x="3" y="3" width="18" height="18" rx="3" /><path d="M8 12h8M12 8v8" />
                </svg>
              )}
              <span className="truncate max-[860px]:hidden">{v.busy ?? name}</span>
              <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            </button>
          </Tooltip>
        )}
      />
      {session ? (
        <>
          {/* Continuer while stopped, Pause while it runs (same place, as in VS Code). */}
          {stopped
            ? button("debugStart", tr("debugToolbar.continue"), tr("debugToolbar.continue"), <Play size={16} strokeWidth={1.75} />, () => actions.debugOrContinue(), { color: "text-accent" })
            : button("debugPause", tr("debugToolbar.pause"), tr("debugToolbar.pause"), <Pause size={16} strokeWidth={1.75} />, actions.pause, { color: "text-accent" })}
          {button("stepOver", tr("debugToolbar.step_over"), tr("debugToolbar.step_over"), <Redo2 size={16} strokeWidth={1.75} />, () => actions.step("next"), { disabled: !stopped })}
          {button("stepInto", tr("debugToolbar.step_into"), tr("debugToolbar.step_into"), <ArrowDownToDot size={16} strokeWidth={1.75} />, () => actions.step("stepIn"), { disabled: !stopped })}
          {button("stepOut", tr("debugToolbar.step_out"), tr("debugToolbar.step_out"), <ArrowUpFromDot size={16} strokeWidth={1.75} />, () => actions.step("stepOut"), { disabled: !stopped })}
        </>
      ) : (
        <>
          {button(task ? "runTask" : "debugRun", task ? runTooltip(task) : tr("debugToolbar.run_without_debugging"), tr("debugToolbar.run_2"),
            <svg width={16} height={16} viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4.5v15l12-7.5Z" fill="currentColor" /></svg>,
            play, { disabled: !!v.busy || !choice, color: "text-accent", blocked })}
          {button("debugStart", task && !debugName ? tr("debugToolbar.no_debug_configuration_linked_to", { display: task.display }) : tr("debugToolbar.debug_2"), tr("debugToolbar.debug_2"), <Bug />, bug, { disabled: !!v.busy, blocked })}
        </>
      )}
      {button(session ? "debugStop" : "stopTask", tr("debugToolbar.stop"), tr("debugToolbar.stop"),
        <svg width={16} height={16} viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" /></svg>,
        stop, { disabled: !session && !stopTarget, color: "text-danger" })}
      {menu.element}
    </div>
  );
}
