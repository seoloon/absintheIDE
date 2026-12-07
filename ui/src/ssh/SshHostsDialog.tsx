import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { Button } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, type SshInspect } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { useSshHosts } from "./sshStore";
import { tr, trn } from "../lib/i18n.ts";

/** A connected host's busiest processes and listening ports; a port can be forwarded to this machine's loopback. */
function Details({ alias }: { alias: string }) {
  const fail = useFail();
  const [info, setInfo] = useState<SshInspect | null>(null);
  const load = () => void core.sshInspect(alias).then(setInfo, fail);
  useEffect(load, [alias]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!info) return <p className="px-2 pb-2 text-[12px] text-text-muted">{tr("sshHostsDialog.reading")}</p>;
  const local = (p: number) => info.forwards.find(([r]) => r === p)?.[1];
  const toggle = async (port: number) => { try { if (local(port)) await core.sshForward(alias, port, true); else await core.sshForward(alias, port); load(); } catch (e) { fail(e); } };
  return (
    <div className="flex flex-col gap-2 px-2 pb-2 text-[12px]">
      <div className="font-medium text-text-muted">{tr("sshHostsDialog.listening_ports")}</div>
      {info.ports.length === 0 && <p className="text-text-muted">{tr("sshHostsDialog.none_or_ss_missing_on")}</p>}
      {info.ports.map((p) => {
        const l = local(p.port);
        return (
          <div key={`${p.address}:${p.port}`} className="flex items-center gap-2">
            <span className="w-14 font-mono">{p.port}</span>
            <span className="min-w-0 flex-1 truncate text-text-muted">{p.process ?? "—"} · {p.address}</span>
            {l ? <button type="button" className="font-mono text-accent hover:underline" onClick={() => void openUrl(`http://localhost:${l}`).catch(() => {})}>localhost:{l}</button> : null}
            <Button variant="secondary" onClick={() => void toggle(p.port)}>{l ? tr("sshHostsDialog.stop") : tr("sshHostsDialog.forward")}</Button>
          </div>
        );
      })}
      <div className="pt-1 font-medium text-text-muted">{tr("sshHostsDialog.processes_most_active")}</div>
      <div className="max-h-40 overflow-auto font-mono text-[11.5px]">
        {info.processes.map((p) => <div key={p.pid} className="flex gap-2"><span className="w-12 text-right">{p.pid}</span><span className="w-12 text-right">{p.cpu.toFixed(1)}%</span><span className="min-w-0 flex-1 truncate">{p.command}</span></div>)}
      </div>
    </div>
  );
}

const dot = (state: string) => (state === "connected" ? "bg-accent" : state === "reconnecting" ? "bg-warning" : "bg-text-muted/40");
const label = (state: string) => (state === "connected" ? tr("sshHostsDialog.connected") : state === "reconnecting" ? tr("sshHostsDialog.reconnecting") : tr("sshHostsDialog.not_connected"));

/** « Hôtes SSH »: the hosts of `~/.ssh/config` and their state; connect, disconnect, reconnect. A host that drops is
 * reconnected by itself while a project of it is open. */
export function SshHostsDialog({ windowLabel, onClose }: { windowLabel: string; onClose: () => void }) {
  const fail = useFail();
  const live = useSshHosts(windowLabel);
  const [names, setNames] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [details, setDetails] = useState<string | null>(null);
  useEffect(() => { void core.sshHosts().then(setNames); }, []);
  const all = [...new Set([...live.map((h) => h.alias), ...names])];
  const run = async (alias: string, f: () => Promise<void>) => { setBusy(alias); try { await f(); } catch (e) { fail(e); } finally { setBusy(null); } };
  return (
    <AppModal onClose={onClose} labelledBy="hosts-title">
      <div className="flex w-[520px] max-w-full flex-col gap-3 p-6">
        <h1 id="hosts-title" className="text-base font-semibold">{tr("sshHostsDialog.ssh_hosts")}</h1>
        {all.length === 0 && <p className="text-[13px] text-text-muted">{tr("sshHostsDialog.no_host_in_ssh_config")}</p>}
        <ul className="flex max-h-[50vh] flex-col gap-1 overflow-auto">
          {all.map((alias) => {
            const h = live.find((x) => x.alias === alias);
            const state = h?.state ?? "offline";
            return (
              <li key={alias} className="flex flex-col">
              <div className="flex items-center gap-3 rounded-md px-2 py-1.5 hover:bg-surface-hover">
                <span className={`size-2 shrink-0 rounded-full ${dot(state)}`} aria-hidden />
                <span className="flex min-w-0 flex-1 flex-col leading-tight">
                  <span className="truncate font-mono text-[13px]">{alias}</span>
                  <span className="truncate text-[11.5px] text-text-muted">{label(state)}{h && h.projects > 0 ? ` · ${trn("count.project", h.projects)}` : ""}{h?.message ? ` · ${h.message}` : ""}</span>
                </span>
                {busy === alias && <LoaderCircle size={14} className="animate-spin text-text-muted" />}
                {state === "offline"
                  ? <Button variant="secondary" disabled={busy !== null} onClick={() => void run(alias, () => core.sshConnect(windowLabel, alias))}>{tr("sshHostsDialog.connect")}</Button>
                  : <Button variant="secondary" disabled={busy !== null} onClick={() => void run(alias, () => core.sshDisconnect(alias))}>{tr("sshHostsDialog.disconnect")}</Button>}
                {state === "reconnecting" && <Button variant="secondary" disabled={busy !== null} onClick={() => void run(alias, () => core.sshConnect(windowLabel, alias))}>{tr("sshHostsDialog.reconnect")}</Button>}
                {state === "connected" && <Button variant="secondary" onClick={() => setDetails(details === alias ? null : alias)}>{details === alias ? tr("sshHostsDialog.hide") : tr("sshHostsDialog.ports_and_processes")}</Button>}
              </div>
              {details === alias && state === "connected" && <Details alias={alias} />}
              </li>
            );
          })}
        </ul>
        <div className="flex justify-end pt-1"><Button type="button" onClick={onClose}>{tr("sshHostsDialog.close")}</Button></div>
      </div>
    </AppModal>
  );
}
