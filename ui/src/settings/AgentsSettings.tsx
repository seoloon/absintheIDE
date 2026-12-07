import { createElement, useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, CircleAlert, CircleHelp, Download, LogIn, RefreshCw, X } from "lucide-react";
import { DropdownMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { agentName } from "../agents/agentsStore";
import { useFail } from "../lib/clipboard";
import { Segmented } from "../lib/Segmented";
import { isNewer } from "./versions";
import { settings, subscribeSettings, updateSettings } from "../lib/settings";
import { useWorkbench } from "../workbench/context";
import { tr } from "../lib/i18n.ts";

type Detection =
  | { state: "missing" } | { state: "installed"; version: string | null } | { state: "needsAuth"; version: string | null } | { state: "broken"; message: string };
type Detected = [id: string, detection: Detection, latest: string | null];
interface Line { label: string; scope: "system" | "ide"; command: string }
interface Actions { install: Line[]; update: Line[]; login: string | null }

const STATE = (d: Detection) =>
  d.state === "installed" ? [tr("agentsSettings.installed"), Check, "text-accent"] as const
  : d.state === "needsAuth" ? [tr("agentsSettings.installed_not_signed_in"), CircleHelp, "text-accent-2"] as const
  : d.state === "broken" ? [tr("agentsSettings.broken"), CircleAlert, "text-danger"] as const
  : [tr("agentsSettings.not_installed"), X, "text-text-muted"] as const;

const button = "inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-md border border-border bg-surface-raised px-2.5 text-[12px] font-medium text-text hover:bg-surface-hover";

/** « Réglages › Agents »: what each agent of the table has on this machine, and the three things that fix it: install,
 * update, sign in. Each types its exact line in a visible terminal, after confirming that line (conception §8). */
export function AgentsSettings() {
  const { windowLabel } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const s = useSyncExternalStore(subscribeSettings, settings);
  const [list, setList] = useState<Detected[] | null>(null);
  const [latest, setLatest] = useState<Record<string, string | null>>({});
  const [checking, setChecking] = useState(false);
  const [actions, setActions] = useState<Record<string, Actions>>({});
  const read = useCallback(async () => {
    const l = await invoke<Detected[]>("agents_detect").catch(() => [] as Detected[]);
    setList(l);
    const entries = await Promise.all(l.map(async ([id]) => [id, await invoke<Actions>("agent_actions", { agent: id }).catch(() => null)] as const));
    setActions(Object.fromEntries(entries.filter((e): e is [string, Actions] => e[1] !== null)));
  }, []);
  useEffect(() => void read(), [read]);

  // « Vérifier les mises à jour »: the npm registry, on this click only (nothing is asked in the background).
  const check = async () => {
    setChecking(true);
    const found = await Promise.all((list ?? []).map(async ([id]) => [id, await invoke<string | null>("agent_latest", { agent: id }).catch(() => null)] as const));
    setLatest(Object.fromEntries(found));
    setChecking(false);
  };
  const run = async (agent: string, kind: "install" | "update" | "login", index: number, command: string, title: string, scope?: string) => {
    const ok = await dialogs.confirm({
      title,
      body: createElement("div", { className: "flex flex-col gap-2 text-[12.5px]" },
        createElement("p", null, scope === "ide" ? tr("agentsSettings.this_line_will_be_typed") : tr("agentsSettings.this_line_will_be_typed_2")),
        createElement("pre", { className: "overflow-x-auto rounded-md border border-border bg-surface-raised px-2 py-1.5 font-mono text-[11.5px]" }, command)),
      confirmLabel: tr("agentsSettings.type_in_a_terminal"),
      destructive: false,
    });
    if (ok !== true) return;
    await invoke("agent_terminal", { window: windowLabel, agent, kind, index }).catch((e) => void fail(String((e as { message?: string })?.message ?? e)));
  };
  const menu = (agent: string, kind: "install" | "update", lines: Line[], title: string): MenuEntry[] =>
    lines.map((l, i): MenuEntry => ({ type: "item", key: `${kind}${i}`, label: l.label, onSelect: () => void run(agent, kind, i, l.command, title, l.scope) }));

  return (
    <div className="flex flex-col gap-3">
      <p className="text-[12.5px] text-text-muted">{tr("agentsSettings.the_agents_the_ide_can")}</p>
      {list === null && <p className="text-[12.5px] text-text-muted">{tr("agentsSettings.looking_for_agents")}</p>}
      {list && list.length > 0 && (
        <button type="button" className={`${button} self-start`} disabled={checking} onClick={() => void check()}><RefreshCw size={14} strokeWidth={1.75} />{checking ? tr("agentsSettings.checking") : tr("agentsSettings.check_for_updates")}</button>
      )}
      {list && list.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          <span className="text-[12.5px]">{tr("agentsSettings.default_agent")}</span>
          <Segmented<string>
            ariaLabel={tr("agentsSettings.default_agent")}
            value={s.defaultAgent ?? ""}
            onChange={(v) => void updateSettings({ defaultAgent: v || null })}
            options={[{ value: "", label: tr("agentsSettings.the_first_installed") }, ...list.map(([id]) => ({ value: id, label: agentName(id) }))]}
          />
        </div>
      )}
      {list?.map(([id, d]) => {
        const [text, Icon, tone] = STATE(d);
        const a = actions[id];
        const missing = d.state === "missing" || d.state === "broken";
        const version = d.state === "installed" || d.state === "needsAuth" ? d.version : null;
        return (
          <div key={id} className="flex flex-col gap-2 rounded-[10px] border border-border bg-surface-raised px-3 py-2.5">
            <div className="flex flex-wrap items-center gap-2">
              <Icon size={15} strokeWidth={1.75} className={`shrink-0 ${tone}`} />
              <span className="font-medium">{agentName(id)}</span>
              <span className="text-[12px] text-text-muted">{text}{version ? ` · ${version}` : ""}</span>
              {id in latest && latest[id] === null && <span className="text-[11px] text-danger">{tr("agentsSettings.check_failed")}</span>}
              {version && latest[id] && (isNewer(latest[id]!, version)
                ? <span className="rounded-full border border-border px-2 text-[11px] text-accent">{tr("agentsSettings.version")}{" "}{latest[id]}{" "}{tr("agentsSettings.available")}</span>
                : <span className="text-[11px] text-text-muted">{tr("agentsSettings.up_to_date")}</span>)}
              <span className="flex-1" />
              {a && missing && a.install.length > 0 && (a.install.length === 1
                ? <button type="button" className={button} onClick={() => void run(id, "install", 0, a.install[0].command, tr("agentsSettings.install", { value: agentName(id) }), a.install[0].scope).then(read)}><Download size={14} strokeWidth={1.75} />{tr("agentsSettings.install_2")}</button>
                : <DropdownMenu items={menu(id, "install", a.install, tr("agentsSettings.install", { value: agentName(id) }))} trigger={(open) => <button type="button" className={button} onClick={open}><Download size={14} strokeWidth={1.75} />{tr("agentsSettings.install_3")}</button>} />)}
              {a && !missing && a.update.length > 0 && (a.update.length === 1
                ? <button type="button" className={button} onClick={() => void run(id, "update", 0, a.update[0].command, tr("agentsSettings.update", { value: agentName(id) }), a.update[0].scope)}><RefreshCw size={14} strokeWidth={1.75} />{tr("agentsSettings.update_2")}</button>
                : <DropdownMenu items={menu(id, "update", a.update, tr("agentsSettings.update", { value: agentName(id) }))} trigger={(open) => <button type="button" className={button} onClick={open}><RefreshCw size={14} strokeWidth={1.75} />{tr("agentsSettings.update_3")}</button>} />)}
              {a?.login && d.state === "needsAuth" && (
                <button type="button" className={button} onClick={() => void run(id, "login", 0, a.login!, tr("agentsSettings.sign_in_to", { value: agentName(id) }))}><LogIn size={14} strokeWidth={1.75} />{tr("agentsSettings.sign_in")}</button>
              )}
              <button type="button" className={button} onClick={() => void read()} aria-label={tr("agentsSettings.reload")}>{tr("agentsSettings.reload")}</button>
            </div>
            {d.state === "broken" && <p className="text-[12px] text-danger">{d.message}</p>}
          </div>
        );
      })}
    </div>
  );
}
