import { useEffect, useRef } from "react";
import { ArrowDownToDot, ArrowUpFromDot, ChevronDown, LoaderCircle, Play, Redo2 } from "lucide-react";
import { DropdownMenu, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import type { DockviewApi } from "dockview-react";
import { Tooltip } from "../lib/Tooltip";
import { core, type CargoTarget, type DebugProposal } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { baseName } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import type { ShortcutId } from "../workbench/keymap";
import { bindShortcuts } from "../workbench/shortcuts";
import { chooseConfig, current, debugView, refreshDebug, setBusy, startConfig, step, stopCurrent, useDebug } from "./session";

/** Files js-debug runs with Node (a script of the project, debugged without writing a configuration by hand). */
export const nodeScript = (path: string) => /\.(m|c)?(j|t)s$/i.test(path);

/** The file of the window's active editor, if any. */
export function activeEditorPath(dock: DockviewApi | null): string | null {
  const kind = (dock?.activePanel?.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind;
  return kind?.type === "editor" ? kind.path ?? null : null;
}

/** Everything that starts, drives and stops debugging, for the toolbar, the shortcuts and the editors' menus. */
export function useDebugActions() {
  const { windowLabel, dock, showPanel } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const show = () => { showPanel("debugConsole"); showPanel("debug"); };

  const start = (name: string, noDebug: boolean) => {
    show();
    startConfig(windowLabel, name, noDebug).catch(fail);
  };

  /** Asks before writing `.absinthe/launch.toml` (its exact new text), then starts the configuration. */
  const confirmAndStart = async (p: DebugProposal, noDebug: boolean) => {
    if (!p.exists) {
      const ok = await dialogs.confirm({
        title: p.creates ? "Créer .absinthe/launch.toml ?" : "Ajouter cette configuration à .absinthe/launch.toml ?",
        body: (
          <div className="flex flex-col gap-2">
            <span>{p.creates ? "Ce fichier sera créé dans le projet :" : "Ces lignes seront ajoutées à la fin du fichier :"}</span>
            <pre className="selectable max-h-60 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text">{p.text}</pre>
          </div>
        ),
        confirmLabel: noDebug ? "Écrire et lancer" : "Écrire et déboguer",
        destructive: false,
      });
      if (ok !== true) return;
      await core.debugAddConfiguration(windowLabel, p.config);
      await refreshDebug(windowLabel);
    }
    start(p.config.name, noDebug);
  };

  const debugFile = (path: string, noDebug = false) => void core.debugPropose(windowLabel, { path }).then((p) => confirmAndStart(p, noDebug)).catch(fail);

  /** « Déboguer » of a rust-analyzer runnable: built for the debugger, then its configuration. */
  const debugCargo = (target: CargoTarget) => {
    setBusy("Compilation…");
    void core.debugPropose(windowLabel, { cargo: target })
      .finally(() => setBusy(null))
      .then((p) => confirmAndStart(p, false))
      .catch((e) => dialogs.confirm({
        title: "Débogage impossible",
        body: <pre className="selectable max-h-72 overflow-auto whitespace-pre-wrap break-words font-mono text-[12px] text-text">{String(e)}</pre>,
        confirmLabel: "Fermer",
        destructive: false,
      }));
  };

  /** `F5`: continue a stopped program; else start the chosen configuration (or one for the open script). */
  const debugOrContinue = (noDebug = false) => {
    const v = debugView();
    if (!noDebug && v.active != null) return void step("continue").catch(fail);
    if (v.sessions.length || v.busy) return;
    if (v.chosen) return start(v.chosen, noDebug);
    const path = activeEditorPath(dock);
    if (path && nodeScript(path)) return debugFile(path, noDebug);
    void dialogs.confirm({
      title: "Aucune configuration de débogage",
      body: v.configError ?? "Ouvrez un script Node (.js, .ts) puis « Déboguer », ou utilisez « Déboguer » du ▶ d’une fonction Rust dans la marge. Les configurations vont dans .absinthe/launch.toml.",
      confirmLabel: "Fermer",
      destructive: false,
    });
  };

  return {
    debugOrContinue,
    debugFile,
    debugCargo,
    step: (command: "next" | "stepIn" | "stepOut") => void step(command).catch(fail),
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

/** Title bar island (jet-01 Main: configuration ▾, ▶ Lancer, insect Déboguer, ■ Arrêter). While a session runs, the
 * stepping buttons join it: Continuer `F5`, Pas à pas principal `F10`, Entrer `F11`, Sortir `Maj+F11`. */
export function DebugToolbar({ className }: { className: string }) {
  const { dock, windowLabel } = useWorkbench();
  const v = useDebug();
  const label = useShortcutLabel();
  const actions = useDebugActions();
  const menu = useContextMenu();
  const session = current(v);
  const stopped = v.active != null;
  const script = activeEditorPath(dock);
  // The debugging keys, from anywhere in the window (the workbench already keeps them from the webview: F5 reloads).
  const ref = useRef(actions);
  ref.current = actions;
  useEffect(() => bindShortcuts((id) => {
    const a = ref.current;
    if (id === "debugStart") a.debugOrContinue();
    else if (id === "debugRun") a.debugOrContinue(true);
    else if (id === "debugStop") a.stop();
    else if (id === "stepOver") a.step("next");
    else if (id === "stepInto") a.step("stepIn");
    else if (id === "stepOut") a.step("stepOut");
  }), []);

  const items: MenuEntry[] = [
    ...(v.configs.length ? [{ type: "label", key: "l", label: "Configurations" } as MenuEntry] : []),
    ...v.configs.map((c): MenuEntry => ({ type: "checkbox-item", key: `c:${c.name}`, label: c.name, checked: c.name === v.chosen, onSelect: () => chooseConfig(c.name) })),
    ...(v.configs.length ? [{ type: "separator", key: "s" } as MenuEntry] : []),
    ...(script && nodeScript(script) ? [{ type: "item", key: "file", label: `Déboguer ${baseName(script)}…`, onSelect: () => actions.debugFile(script) } as MenuEntry] : []),
    { type: "item", key: "reload", label: "Relire .absinthe/launch.toml", onSelect: () => void refreshDebug(windowLabel) },
  ];

  const button = (id: ShortcutId, text: string, icon: React.ReactNode, onClick: () => void, opts: { disabled?: boolean; color?: string } = {}) => (
    <Tooltip label={text} shortcut={label(id)} side="bottom">
      <button type="button" aria-label={text} onClick={onClick} disabled={opts.disabled} className={`${iconBtn} ${opts.color ?? "text-text-muted hover:text-text"}`}>
        {icon}
      </button>
    </Tooltip>
  );

  const name = session ? session.name : v.chosen ?? (v.configError ? "launch.toml illisible" : "Aucune configuration");
  return (
    <div className={className} onContextMenu={(e) => menu.open(e, items)}>
      <DropdownMenu
        items={items}
        trigger={(open) => (
          <Tooltip label={v.configError ?? (session ? (stopped ? "Session arrêtée" : "Session en cours") : "Configuration de débogage")} side="bottom">
            <button type="button" onClick={open} className="flex h-7 max-w-[220px] items-center gap-1.5 rounded-md px-2 text-[12.5px] text-text hover:bg-surface-hover">
              {v.busy ? (
                <LoaderCircle size={14} strokeWidth={1.75} className="shrink-0 animate-spin text-text-muted" />
              ) : session ? (
                <span className={`size-1.5 shrink-0 rounded-full ${stopped ? "bg-accent-2" : "bg-accent"}`} />
              ) : (
                <svg width={14} height={14} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" className="shrink-0 text-[var(--absinthe-syntax-type)]" aria-hidden="true">
                  <rect x="3" y="3" width="18" height="18" rx="3" /><path d="M8 12h8M12 8v8" />
                </svg>
              )}
              <span className="truncate">{v.busy ?? name}</span>
              <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            </button>
          </Tooltip>
        )}
      />
      {session ? (
        <>
          {button("debugStart", "Continuer", <Play size={16} strokeWidth={1.75} />, () => actions.debugOrContinue(), { disabled: !stopped, color: "text-accent" })}
          {button("stepOver", "Pas à pas principal", <Redo2 size={16} strokeWidth={1.75} />, () => actions.step("next"), { disabled: !stopped })}
          {button("stepInto", "Entrer", <ArrowDownToDot size={16} strokeWidth={1.75} />, () => actions.step("stepIn"), { disabled: !stopped })}
          {button("stepOut", "Sortir", <ArrowUpFromDot size={16} strokeWidth={1.75} />, () => actions.step("stepOut"), { disabled: !stopped })}
        </>
      ) : (
        <>
          {button("debugRun", "Lancer sans débogage",
            <svg width={16} height={16} viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4.5v15l12-7.5Z" fill="currentColor" /></svg>,
            () => actions.debugOrContinue(true), { disabled: !!v.busy, color: "text-accent" })}
          {button("debugStart", "Déboguer", <Bug />, () => actions.debugOrContinue(), { disabled: !!v.busy })}
        </>
      )}
      {button("debugStop", "Arrêter",
        <svg width={16} height={16} viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" /></svg>,
        actions.stop, { disabled: !session, color: "text-danger" })}
      {menu.element}
    </div>
  );
}
