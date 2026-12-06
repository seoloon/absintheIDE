import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronRight, Square, Copy, ExternalLink, FileSearch, Play, RefreshCw, RotateCw, SquareTerminal, Trash2 } from "lucide-react";
import { Button, IconButton, useContextMenu, useDialogs, type DialogsValue, type MenuEntry } from "@coresys/cscl-ui";
import { copyText, useFail, type Fail } from "../lib/clipboard";
import { Tooltip } from "../lib/Tooltip";
import { PanelHeading } from "../dock/PanelHeading";
import { useWorkbench } from "../workbench/context";
import { blockedLabel, useRestricted } from "../project/projectStore";
import { docker, followLogs, reopen, setStats, startDocker, useDocker, switchHost } from "./dockerStore";
import { groupContainers, logTime, stripAnsi, subtitle, type ComposeInfo, type DockerContainer, type DockerView, type Group, type LogLine } from "./dockerModel";

type Tab = "containers" | "images" | "volumes" | "networks";
const TABS: [Tab, string][] = [["containers", "Conteneurs"], ["images", "Images"], ["volumes", "Volumes"], ["networks", "Réseaux"]];
const pre = "selectable max-h-[50vh] overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";
const badge = "inline-flex h-[22px] items-center rounded-full border px-2.5 text-[11px] font-medium normal-case tracking-normal";

const stateBadge = (v: DockerView | null): [string, string] => {
  switch (v?.state.kind) {
    case "running": case "cliMissing": return ["Moteur actif", "border-accent/40 bg-accent-muted text-accent"];
    case "stopped": return ["Arrêté", "border-border text-text-muted"];
    case "notInstalled": return ["Absent", "border-border text-text-muted"];
    case "error": return ["Erreur", "border-danger/40 text-danger"];
    default: return ["…", "border-border text-text-muted"];
  }
};

/** What the window needs to type a Docker command in a terminal. */
interface Runner { windowLabel: string; dialogs: DialogsValue; fail: Fail; focus: (panelId: string) => void }

async function terminal(r: Runner, request: Parameters<typeof docker.terminal>[1]) {
  try {
    r.focus((await docker.terminal(r.windowLabel, request)).id);
  } catch (e) {
    r.fail(e);
  }
}

/** `up` of Compose: the first time this machine runs this file, its services and images are listed first. */
async function composeRun(r: Runner, action: "up" | "stop" | "restart" | "down" | "downVolumes", services: string[], info: ComposeInfo | null) {
  if (!info?.file) return void r.fail("Aucun fichier Compose dans ce projet.");
  let approved: string | null = null;
  if (action === "up" && !info.approved) {
    const ok = await r.dialogs.confirm({
      title: `Lancer ${info.file} ?`,
      body: (
        <div className="flex flex-col gap-2">
          <span>Ce fichier n’a jamais été lancé depuis ce projet sur cette machine. Il peut démarrer ces services, publier des ports et monter des dossiers de l’ordinateur :</span>
          <pre className={pre}>{info.services.map((s) => `${s.name}${s.image ? ` · ${s.image}` : ""}`).join("\n")}</pre>
          <span className="text-text-muted">Lisez le fichier avant de continuer ; la commande sera tapée dans un terminal visible.</span>
        </div>
      ),
      confirmLabel: "Lancer", destructive: false,
    });
    if (ok !== true) return;
    approved = info.hash;
  }
  if (action === "down" || action === "downVolumes") {
    const ok = await r.dialogs.confirm({
      title: action === "down" ? "Arrêter et supprimer les conteneurs ?" : "Supprimer les conteneurs ET leurs volumes ?",
      body: (
        <div className="flex flex-col gap-2">
          <span>`docker compose down{action === "downVolumes" ? " -v" : ""}` supprimera les conteneurs du projet « {info.project} ».</span>
          {action === "downVolumes" && <span className="text-danger">Les volumes nommés du projet et leurs données seront perdus.</span>}
        </div>
      ),
      confirmLabel: "Supprimer", destructive: true,
    });
    if (ok !== true) return;
  }
  await terminal(r, { kind: "compose", action, services, approved });
}

function Dot({ state }: { state: string }) {
  const color = state === "running" ? "bg-accent" : state === "restarting" || state === "paused" ? "bg-accent-2" : "bg-text-muted/60";
  return <span aria-hidden className={`size-2 shrink-0 rounded-full ${color}`} />;
}

function Row({ title, sub, state, selected, cpu, grey, action, onClick, onMenu, onAction }: {
  title: string; sub: string; state: string; selected?: boolean; cpu?: string; grey?: boolean;
  action: { label: string; icon: "play" | "stop"; disabled?: boolean }; onClick?: () => void; onMenu?: (e: React.MouseEvent) => void; onAction: () => void;
}) {
  return (
    <div
      role="option" aria-selected={selected} tabIndex={0} onClick={onClick} onContextMenu={onMenu}
      onKeyDown={(e) => { if (e.key === "Enter") onClick?.(); }}
      className={`mx-1.5 flex h-[44px] cursor-default items-center gap-2.5 rounded-md px-2.5 ${selected ? "bg-accent-muted" : "hover:bg-surface-hover"} ${grey ? "opacity-60" : ""}`}
    >
      <Dot state={state} />
      <div className="min-w-0 flex-1">
        <div className="truncate text-[13px] font-medium text-text">{title}</div>
        <div className="truncate text-[11px] text-text-muted">{sub}</div>
      </div>
      {cpu && <span className="shrink-0 text-[11px] tabular-nums text-text-muted">{cpu}</span>}
      <Tooltip label={action.label} side="top">
        <IconButton aria-label={`${action.label} ${title}`} size="sm" variant="ghost" disabled={action.disabled} onClick={(e) => { e.stopPropagation(); onAction(); }}>
          {action.icon === "play" ? <Play size={14} strokeWidth={1.75} /> : <Square size={14} strokeWidth={1.75} />}
        </IconButton>
      </Tooltip>
    </div>
  );
}

function LogsBox({ container, lines, follow, setFollow }: { container: string | null; lines: LogLine[]; follow: boolean; setFollow: (v: boolean) => void }) {
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => { if (follow) end.current?.scrollIntoView({ block: "end" }); }, [lines, follow]);
  return (
    <section aria-label="Journaux" className="mx-2.5 mb-2.5 flex min-h-[140px] flex-1 flex-col overflow-hidden rounded-lg border border-border bg-bg">
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-border px-3 text-[12px] text-text-muted">
        <span className="truncate">Journaux{container ? ` · ${container}` : ""}</span>
        <button type="button" aria-pressed={follow} onClick={() => setFollow(!follow)} className={`rounded-md px-2 py-0.5 hover:text-text ${follow ? "text-accent" : ""}`}>Suivre</button>
      </div>
      <div className="selectable min-h-0 flex-1 overflow-auto px-3 py-2 font-mono text-[11.5px] leading-[1.55]">
        {container === null && <p className="font-sans text-text-muted">Choisissez un conteneur pour suivre ses journaux.</p>}
        {lines.map((l, i) => (
          <div key={i} className={`whitespace-pre-wrap break-all ${l.stream === "err" ? "text-accent-2" : "text-text"}`}>
            <span className="text-text-muted">{logTime(l.ts)}</span> {stripAnsi(l.text)}
          </div>
        ))}
        <div ref={end} />
      </div>
    </section>
  );
}

/** « Docker » (jet-01 Data, right column): the engine's containers (Compose projects, then the others), images, volumes
 * and networks; the selected container's log; every action in the menus, nothing removed without naming it. */
/** « Machine »: this computer's Docker, or a connected SSH host's (hidden while none is connected). */
function HostPicker() {
  const [hosts, setHosts] = useState<{ current: string | null; connected: string[] }>({ current: null, connected: [] });
  const load = useCallback(() => void docker.hosts().then(setHosts), []);
  useEffect(load, [load]);
  if (hosts.connected.length === 0 && !hosts.current) return null;
  return (
    <select aria-label="Machine" value={hosts.current ?? ""} onFocus={load}
      onChange={(e) => { const h = e.target.value || null; setHosts((o) => ({ ...o, current: h })); void switchHost(h); }}
      className="h-6 max-w-[140px] rounded-md border border-border bg-surface-raised px-1 text-[11px] normal-case tracking-normal text-text">
      <option value="">Cet ordinateur</option>
      {hosts.connected.map((h) => <option key={h} value={h}>{h}</option>)}
    </select>
  );
}

export function DockerPanel(props: IDockviewPanelProps) {
  const { windowLabel } = useWorkbench();
  const fail = useFail();
  const dialogs = useDialogs();
  const menu = useContextMenu();
  const restricted = useRestricted();
  const { view, failure, logs, stats } = useDocker();
  const [tab, setTab] = useState<Tab>("containers");
  const [selected, setSelected] = useState<string | null>(null);
  const [follow, setFollow] = useState(true);
  const [collapsed, setCollapsed] = useState<Set<string | null>>(new Set());
  const [compose, setCompose] = useState<ComposeInfo | null>(null);
  const [starting, setStarting] = useState(false);
  const run: Runner = useMemo(() => ({ windowLabel, dialogs, fail, focus: (id) => props.containerApi.getPanel(id)?.api.setActive() }), [windowLabel, dialogs, fail, props.containerApi]);

  useEffect(() => startDocker(windowLabel), [windowLabel]);
  useEffect(() => { void docker.composeInfo(windowLabel).then(setCompose, () => setCompose(null)); }, [windowLabel]);
  const running = view?.state.kind === "running" || view?.state.kind === "cliMissing";
  const snapshot = view?.snapshot ?? null;

  // CPU % of the running containers shown, every 2 s (the engine is asked only while the panel is open).
  const runningIds = useMemo(() => (snapshot?.containers ?? []).filter((c) => c.state === "running").map((c) => c.id), [snapshot]);
  useEffect(() => {
    if (!runningIds.length) return;
    const tick = () => void docker.stats(runningIds).then(setStats, () => {});
    tick();
    const t = setInterval(tick, 2000);
    return () => clearInterval(t);
  }, [runningIds]);

  // « Démarrer Docker Desktop »: asks again every 2 s, 120 s at most.
  useEffect(() => {
    if (!starting) return;
    const t0 = Date.now();
    const t = setInterval(() => { void reopen(); if (Date.now() - t0 > 120_000) setStarting(false); }, 2000);
    return () => clearInterval(t);
  }, [starting]);
  useEffect(() => { if (running) setStarting(false); }, [running]);

  const select = useCallback((id: string | null) => { setSelected(id); followLogs(id); }, []);
  const act = (id: string, action: "start" | "stop" | "restart") => void docker.act(id, action).catch(fail);

  const remove = async (c: DockerContainer) => {
    let volumes = false;
    const ok = await dialogs.confirm({
      title: `Supprimer le conteneur « ${c.name} » ?`,
      body: (
        <div className="flex flex-col gap-2">
          <span>Le conteneur <b>{c.name}</b> ({c.image}) sera supprimé. Son système de fichiers interne est perdu.</span>
          <label className="flex items-center gap-2 text-text-muted"><input type="checkbox" onChange={(e) => { volumes = e.target.checked; }} />Supprimer aussi ses volumes anonymes</label>
        </div>
      ),
      confirmLabel: "Supprimer", destructive: true,
    });
    if (ok === true) { if (selected === c.id) select(null); void docker.act(c.id, "remove", c.name, volumes).catch(fail); }
  };

  const inspect = (c: DockerContainer) => docker.inspect(c.id).then((j) => dialogs.confirm({ title: `Inspecter ${c.name}`, body: <pre className={pre}>{JSON.stringify(j, null, 2)}</pre>, confirmLabel: "Fermer", destructive: false }), fail);

  const containerMenu = (e: React.MouseEvent, c: DockerContainer) => {
    e.preventDefault();
    e.stopPropagation();
    const on = c.state === "running";
    const port = c.ports.find((p) => p.public);
    const entries: MenuEntry[] = [
      on ? { type: "item", icon: Square, key: "stop", label: "Arrêter", onSelect: () => act(c.id, "stop") } : { type: "item", icon: Play, key: "start", label: "Démarrer", onSelect: () => act(c.id, "start") },
      { type: "item", icon: RotateCw, key: "restart", label: "Redémarrer", onSelect: () => act(c.id, "restart") },
      { type: "item", icon: SquareTerminal, key: "exec", label: "Ouvrir un terminal", disabled: !on, onSelect: () => void terminal(run, { kind: "exec", id: c.id }) },
      { type: "item", icon: FileSearch, key: "logs", label: "Journaux", onSelect: () => select(c.id) },
      { type: "item", icon: FileSearch, key: "inspect", label: "Inspecter", onSelect: () => void inspect(c) },
      { type: "item", icon: ExternalLink, key: "port", label: port ? `Ouvrir localhost:${port.public}` : "Ouvrir le port", disabled: !port, onSelect: () => port && void openUrl(`http://localhost:${port.public}`).catch(fail) },
      { type: "separator", key: "s1" },
      { type: "item", icon: Copy, key: "id", label: "Copier l’ID", onSelect: () => void copyText(c.id, fail) },
      { type: "item", icon: Copy, key: "name", label: "Copier le nom", onSelect: () => void copyText(c.name, fail) },
      { type: "separator", key: "s2" },
      { type: "item", icon: Trash2, key: "rm", label: "Supprimer…", danger: true, onSelect: () => void remove(c) },
    ];
    menu.open(e, entries);
  };

  const groupMenu = (e: React.MouseEvent, g: Group) => {
    if (!g.project) return;
    e.preventDefault();
    const item = (key: string, label: string, icon: typeof Play, action: Parameters<typeof composeRun>[1], danger = false): MenuEntry =>
      ({ type: "item", icon, key, label: blockedLabel(label, restricted), danger, disabled: restricted, onSelect: () => void composeRun(run, action, [], compose) });
    menu.open(e, [
      item("up", "Démarrer le projet (up -d)", Play, "up"),
      item("stop", "Arrêter", Square, "stop"),
      item("restart", "Redémarrer", RotateCw, "restart"),
      { type: "separator", key: "s" },
      item("down", "Supprimer les conteneurs (down)…", Trash2, "down", true),
      item("downv", "Supprimer conteneurs et volumes (down -v)…", Trash2, "downVolumes", true),
    ]);
  };

  const groups = useMemo(() => groupContainers(snapshot?.containers ?? [], compose?.file ? { project: compose.project, services: compose.services.map((s) => s.name) } : undefined), [snapshot, compose]);
  const [badgeText, badgeClass] = stateBadge(view);
  const hint = view?.state.kind === "stopped" ? view.state.app : null;

  let body: React.ReactNode;
  if (failure) body = <p className="selectable m-3.5 text-[12px] text-danger">{failure}</p>;
  else if (!view) body = <p className="m-3.5 text-[12px] text-text-muted">Recherche du moteur Docker…</p>;
  else if (view.state.kind === "stopped" || view.state.kind === "notInstalled" || view.state.kind === "error") {
    const installed = view.state.kind === "stopped";
    body = (
      <div className="flex flex-col items-start gap-3 p-3.5 text-[12px] text-text-muted">
        <p>{view.state.kind === "error" ? view.state.message : installed ? "Docker n’est pas démarré." : "Docker n’est pas installé sur cet ordinateur."}</p>
        {hint && <Button disabled={starting} onClick={() => { setStarting(true); void docker.startEngine().catch((e) => { setStarting(false); fail(e); }); }}>{starting ? "Démarrage…" : "Démarrer Docker Desktop"}</Button>}
        {view.state.kind === "notInstalled" && (
          <Button onClick={async () => {
            const line = await docker.installCommand();
            if (!line) return void openUrl("https://docs.docker.com/get-docker/").catch(fail);
            const ok = await dialogs.confirm({
              title: "Installer Docker Desktop ?",
              body: <div className="flex flex-col gap-2"><span>Cette commande sera tapée dans un terminal visible :</span><pre className={pre}>{line}</pre><span className="text-text-muted">Docker Desktop demande les droits d’administrateur, et WSL sous Windows.</span></div>,
              confirmLabel: "Installer", destructive: false,
            });
            if (ok === true) await terminal(run, { kind: "install" });
          }}>Installer Docker Desktop</Button>
        )}
        <button type="button" onClick={() => void reopen()} className="inline-flex items-center gap-1.5 hover:text-text"><RefreshCw size={13} strokeWidth={1.75} />Réessayer</button>
      </div>
    );
  } else {
    const list = (items: { key: string; title: string; sub: string }[], menuFor: (key: string) => MenuEntry[]) => (
      <div role="listbox" className="flex flex-col gap-px py-1">
        {items.length === 0 && <p className="mx-3.5 my-2 text-[12px] text-text-muted">Aucun élément.</p>}
        {items.map((i) => (
          <div key={i.key} onContextMenu={(e) => { e.preventDefault(); menu.open(e, menuFor(i.key)); }} className="mx-1.5 flex h-[40px] cursor-default flex-col justify-center rounded-md px-2.5 hover:bg-surface-hover">
            <span className="truncate text-[13px] text-text">{i.title}</span>
            <span className="truncate text-[11px] text-text-muted">{i.sub}</span>
          </div>
        ))}
      </div>
    );
    const copy = (key: string): MenuEntry[] => [{ type: "item", icon: Copy, key: "copy", label: "Copier le nom", onSelect: () => void copyText(key, fail) }];
    const mb = (n: number) => `${(n / 1e6).toFixed(n > 1e8 ? 0 : 1)} Mo`;
    body = (
      <>
        {view.state.kind === "cliMissing" && <p className="mx-3.5 mb-2 text-[11px] text-accent-2">La commande « docker » est absente : Compose et le téléchargement d’images sont désactivés.</p>}
        <div className="min-h-0 overflow-auto">
          {tab === "containers" && groups.map((g) => {
            const shut = collapsed.has(g.project);
            return (
              <div key={g.project ?? "other"}>
                <button type="button" onContextMenu={(e) => groupMenu(e, g)} onClick={() => setCollapsed((s) => { const n = new Set(s); if (n.has(g.project)) n.delete(g.project); else n.add(g.project); return n; })}
                  className="flex h-8 w-full items-center gap-1.5 px-3 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted hover:text-text">
                  {shut ? <ChevronRight size={14} strokeWidth={1.75} /> : <ChevronDown size={14} strokeWidth={1.75} />}
                  <span className="flex-1 truncate text-left">{g.project ? `Compose · ${g.project}` : "Autres"}</span>
                  {g.project && <span className="tabular-nums">{g.running}/{g.total}</span>}
                </button>
                {!shut && (
                  <div role="listbox" className="flex flex-col gap-px pb-1">
                    {g.containers.map((c) => (
                      <Row key={c.id} title={c.compose?.[1] ?? c.name} sub={c.state === "running" ? subtitle(c) : c.status || c.state} state={c.state} selected={selected === c.id}
                        cpu={c.state === "running" && stats[c.id] ? `${stats[c.id].cpuPercent.toFixed(1).replace(".", ",")} %` : undefined}
                        action={c.state === "running" ? { label: "Arrêter", icon: "stop" } : { label: "Démarrer", icon: "play" }}
                        onClick={() => select(c.id)} onMenu={(e) => containerMenu(e, c)} onAction={() => act(c.id, c.state === "running" ? "stop" : "start")} />
                    ))}
                    {g.missing.map((s) => (
                      <Row key={s} grey title={s} sub="pas encore créé" state="created" action={{ label: "Démarrer", icon: "play", disabled: restricted }} onAction={() => void composeRun(run, "up", [s], compose)} />
                    ))}
                  </div>
                )}
              </div>
            );
          })}
          {tab === "containers" && groups.length === 0 && <p className="mx-3.5 my-2 text-[12px] text-text-muted">Aucun conteneur.</p>}
          {tab === "images" && list((snapshot?.images ?? []).map((i) => ({ key: i.tags[0] ?? i.id, title: i.tags[0] ?? i.id.slice(7, 19), sub: `${mb(i.size)} · ${i.containers < 0 ? "?" : i.containers} conteneur(s)` })), (key) => [
            ...copy(key), { type: "item", icon: RefreshCw, key: "pull", label: "Mettre à jour (pull)", disabled: key.startsWith("sha256:") || view.state.kind === "cliMissing", onSelect: () => void terminal(run, { kind: "pull", image: key }) }])}
          {tab === "volumes" && list((snapshot?.volumes ?? []).map((v) => ({ key: v.name, title: v.name, sub: v.driver })), copy)}
          {tab === "networks" && list((snapshot?.networks ?? []).map((n) => ({ key: n.name, title: n.name, sub: `${n.driver} · ${n.scope}` })), copy)}
        </div>
      </>
    );
  }

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">Docker</span>
        <HostPicker />
        <span className={`${badge} ${badgeClass}`}>{badgeText}</span>
      </PanelHeading>
      {running && (
        <div role="tablist" className="flex shrink-0 gap-1 px-2.5 pb-2">
          {TABS.map(([id, label]) => (
            <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)}
              className={`rounded-md px-2.5 py-1 text-[13px] ${tab === id ? "bg-accent-muted text-accent" : "text-text-muted hover:text-text"}`}>{label}</button>
          ))}
        </div>
      )}
      {body}
      {running && tab === "containers" && <LogsBox container={logs.container && snapshot?.containers.find((c) => c.id === logs.container)?.name || logs.container} lines={logs.lines} follow={follow} setFollow={setFollow} />}
      {menu.element}
    </div>
  );
}
