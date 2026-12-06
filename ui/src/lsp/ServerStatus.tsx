import { useCallback, useMemo, useSyncExternalStore } from "react";
import { Check, CircleAlert, CircleX, LoaderCircle, RotateCw, ScrollText, ShieldOff, TriangleAlert, X } from "lucide-react";
import { useContextMenu } from "@coresys/cscl-ui";
import { core, onCore, type LspState } from "../lib/core";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { countProblems, isUnder } from "./problems";
import { diagnosticsStore, useDiagnosticsVersion } from "./clients";

/** The « Sortie » entry of an invalid user `languages.toml`. */
export const CONFIG = "languages.toml";

// Language servers of the app (one store per window), fed by `lspStatus` events; stopped ones leave it.
const states = new Map<string, LspState>();
let configError: string | null = null;
let version = 0;
const watchers = new Set<() => void>();
let started = false;

function changed() {
  version++;
  for (const w of watchers) w();
}

function start(windowLabel: string) {
  started = true;
  const fresh = new Set<string>();
  void onCore(windowLabel, (e) => {
    if (e.type !== "lspStatus") return;
    fresh.add(e.server);
    if (e.state.kind === "stopped") states.delete(e.server);
    else states.set(e.server, e.state);
    changed();
  }).then(() => core.lspServers()).then((all) => {
    // Events received meanwhile are newer than this snapshot.
    for (const s of all.servers) if (!fresh.has(s.server) && s.state.kind !== "stopped") states.set(s.server, s.state);
    configError = all.configError;
    changed();
  }, () => {});
}

export interface Servers { states: ReadonlyMap<string, LspState>; configError: string | null }

/** Every running server's state (key `id@root`) and the `languages.toml` error, kept up to date. */
export function useServers(windowLabel: string): Servers {
  const subscribe = useCallback((l: () => void) => {
    if (!started) start(windowLabel);
    watchers.add(l);
    return () => void watchers.delete(l);
  }, [windowLabel]);
  useSyncExternalStore(subscribe, () => version);
  return { states, configError };
}

// « Sortie » shows this entry (a server key or CONFIG) when it opens; the status bar sets it.
let outputEntry: string | null = null;
const outputWatchers = new Set<() => void>();
export function selectOutput(entry: string) {
  outputEntry = entry;
  for (const w of outputWatchers) w();
}
export function useOutputEntry(): string | null {
  return useSyncExternalStore((l) => { outputWatchers.add(l); return () => void outputWatchers.delete(l); }, () => outputEntry);
}

export const serverId = (key: string) => key.slice(0, key.indexOf("@"));
export const serverRoot = (key: string) => key.slice(key.indexOf("@") + 1);

/** Why a failed server stopped (the first line of its message: the rest is the end of its log, in « Sortie »). */
export const failure = (s: LspState): string | null => (s.kind === "failed" ? s.message.split("\n")[0] : null);

export function stateLabel(s: LspState): string {
  switch (s.kind) {
    case "starting": return "Démarrage…";
    case "running": return s.busy ? "Analyse en cours…" : "Prêt";
    case "restarting": return `Relancé (${s.attempt}/3)`;
    case "failed": return "En échec";
    case "stopped": return "Arrêté";
    case "restricted": return "Mode restreint : non démarré";
  }
}

/** The project's servers (roots inside it), in a stable order. */
export function projectServers(servers: Servers, root: string): [string, LspState][] {
  return [...servers.states].filter(([k]) => isUnder(serverRoot(k), root)).sort(([a], [b]) => a.localeCompare(b));
}

const item = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted hover:bg-surface-hover hover:text-text";

/** Status bar (design jet-01): `✗ n ⚠ m` → « Problèmes », then each server of the project (`✓ rust-analyzer`,
 * activity, `✗` when it failed) → its « Sortie ». */
export function ServerStatus() {
  const { windowLabel, workspace, showPanel } = useWorkbench();
  const shortcut = useShortcutLabel();
  const servers = useServers(windowLabel);
  const v = useDiagnosticsVersion(windowLabel);
  const counts = useMemo(() => countProblems(diagnosticsStore, workspace.root), [v, workspace.root]);
  const output = (entry: string) => { selectOutput(entry); showPanel("output"); };
  const menu = useContextMenu();
  const fail = useFail();
  const problems = { type: "item", icon: CircleAlert, key: "problems", label: "Afficher les problèmes", shortcut: shortcut("problems"), onSelect: () => showPanel("problems") } as const;

  return (
    <>
      <Tooltip label="Problèmes" shortcut={shortcut("problems")}>
        <button type="button" className={item} aria-label={`Problèmes : ${counts.error} erreurs, ${counts.warning} avertissements`} onClick={() => showPanel("problems")} onContextMenu={(e) => menu.open(e, [problems])}>
          <CircleX size={14} strokeWidth={1.75} className="text-danger" />{counts.error}
          <TriangleAlert size={14} strokeWidth={1.75} className="text-accent-2" />{counts.warning}
        </button>
      </Tooltip>
      {servers.configError && (
        <Tooltip label="languages.toml ignoré : voir la sortie">
          <button type="button" className={item} onClick={() => output(CONFIG)} onContextMenu={(e) => menu.open(e, [{ type: "item", icon: ScrollText, key: "out", label: "Afficher la sortie", onSelect: () => output(CONFIG) }])}>
            <X size={14} strokeWidth={1.75} className="text-danger" />languages.toml
          </button>
        </Tooltip>
      )}
      {projectServers(servers, workspace.root).map(([key, state]) => (
        <Tooltip key={key} label={`${serverId(key)} : ${failure(state) ?? stateLabel(state)} · afficher la sortie`}>
          <button
            type="button"
            className={item}
            onClick={() => output(key)}
            onContextMenu={(e) => menu.open(e, [
              { type: "item", icon: RotateCw, key: "restart", label: "Redémarrer", onSelect: () => void core.lspRestart(key).catch(fail) },
              { type: "item", icon: ScrollText, key: "out", label: "Afficher la sortie", onSelect: () => output(key) },
            ])}
          >
            {state.kind === "failed" ? (
              <X size={14} strokeWidth={1.75} className="text-danger" />
            ) : state.kind === "restricted" ? (
              <ShieldOff size={14} strokeWidth={1.75} />
            ) : state.kind === "running" && !state.busy ? (
              <Check size={14} strokeWidth={1.75} className="text-accent" />
            ) : (
              <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />
            )}
            {serverId(key)}
          </button>
        </Tooltip>
      ))}
      {menu.element}
    </>
  );
}
