import { useEffect, useMemo, useState } from "react";
import { AppModal } from "../lib/AppModal";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { FolderOpen, GitBranch, Server, Search, Settings, X } from "lucide-react";
import { Button, Kbd, useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { WanderingDots } from "./WanderingDots";
import { Tooltip } from "../lib/Tooltip";
import { Segmented } from "../lib/Segmented";
import { TitleRowFrame, WindowControlsIsland } from "./TitleRow";
import { Mark } from "../brand/Mark";
import wordmark from "../brand/wordmark.svg?raw";
import { core, type HomeFound, type HomeOverview, type RecentProject } from "../lib/core";
import { CloneDialog } from "./home/CloneDialog";
import { SshDialog } from "./home/SshDialog";
import { sshAlias } from "../ssh/sshStore";
import { DetectionCard } from "./home/DetectionCard";
import { SettingsTabs, type SettingsTab } from "../settings/SettingsPanel";
import { isMac } from "./keymap";
import { bindShortcuts } from "./shortcuts";
import { open as pickFolder } from "@tauri-apps/plugin-dialog";

const initials = (name: string) => {
  const words = name.split(/[\s._-]+/).filter(Boolean);
  return (words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2)).toUpperCase();
};

function when(openedAt: number): string {
  const opened = new Date(openedAt * 1000);
  const now = new Date();
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(now) - day(opened)) / 86400000);
  if (days <= 0) return opened.getHours() < 12 ? "ce matin" : "aujourd’hui";
  if (days === 1) return "hier";
  if (days < 7) return opened.toLocaleDateString("fr-FR", { weekday: "short" });
  return opened.toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
}

/** Window without a project — design jet-01 « Accueil », values from screens/Welcome.html.
 * Open a folder or a recent project, in this window or a new one; the theme lives in « Réglages ». */
export function Home({ windowLabel }: { windowLabel: string }) {
  // The installed version (the bundle's), never a literal.
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => void getVersion().then(setVersion, () => {}), []);
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const menu = useContextMenu();
  // Off the list right away; written back if the core refuses.
  const forget = (path: string) => {
    const before = recent;
    setRecent(recent.filter((r) => r.path !== path));
    if (selected === path) setSelected(null);
    core.forgetRecentProject(path).catch(() => setRecent(before));
  };
  const [target, setTarget] = useState<"thisWindow" | "newWindow">("thisWindow");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [cloning, setCloning] = useState(false);
  const [ssh, setSsh] = useState(false);
  const [overview, setOverview] = useState<Record<string, HomeOverview>>({});
  const [found, setFound] = useState<HomeFound | null>(null);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const dialogs = useDialogs();
  useEffect(() => void core.recentProjects().then((r) => { setRecent(r); setSelected(r[0]?.path ?? null); }), []);

  useEffect(() => {
    if (recent.length) void core.homeOverview(recent.map((r) => r.path)).then((o) => setOverview(Object.fromEntries(o.map((x) => [x.path, x]))), () => {});
  }, [recent]);
  // The card follows the selection; an older answer never replaces a newer one.
  useEffect(() => {
    let alive = true;
    setFound(null);
    if (selected) void core.homeDetect(selected).then((f) => alive && setFound(f), () => {});
    return () => { alive = false; };
  }, [selected]);

  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return f ? recent.filter((r) => r.name.toLowerCase().includes(f) || r.path.toLowerCase().includes(f)) : recent;
  }, [filter, recent]);

  const open = async (path: string) => {
    // A remote project: its host is connected first (its questions come as cards).
    const alias = sshAlias(path);
    if (alias) { try { await core.sshConnect(windowLabel, alias); } catch (e) { await dialogs.confirm({ title: `Connexion à « ${alias} » impossible`, body: String(e), confirmLabel: "Fermer", destructive: false }); return; } }
    try {
      await core.openProject(path, windowLabel, target);
    } catch (e) {
      await dialogs.confirm({ title: "Impossible d'ouvrir le projet", body: String(e), confirmLabel: "Fermer", destructive: false });
    }
  };
  // « Ouvrir un dossier » follows the « Cette fenêtre / Nouvelle fenêtre » choice, like the recent projects.
  const openFolder = async () => {
    const folder = await pickFolder({ directory: true, multiple: false });
    if (folder) await open(folder);
  };

  useEffect(() => bindShortcuts((id, e) => {
    if (id !== "openProject" && id !== "settings" && id !== "newWindow" && id !== "help") return;
    e.preventDefault();
    if (id === "openProject") void openFolder();
    else if (id === "settings") setSettingsOpen(true);
    else if (id === "help") window.dispatchEvent(new Event("absinthe:help"));
    else void core.newWindow(windowLabel);
  }));

  return (
    <div className="relative isolate flex h-full flex-col bg-bg">
      <WanderingDots />
      {/* Window controls float over the page, as in the mockup: the card stays centred in the window. */}
      <div className="absolute inset-x-0 top-0 z-10">
        <TitleRowFrame>
          <div className="flex-1" />
          <WindowControlsIsland />
        </TitleRowFrame>
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center p-10 max-[900px]:px-4 max-[900px]:pb-4 max-[900px]:pt-14">
        <div className="flex max-h-full min-h-[min(600px,100%)] w-full max-w-[1040px] overflow-hidden rounded-[14px] border border-border bg-surface shadow-float max-[900px]:h-full max-[900px]:flex-col">
          {/* Left column */}
          <section className="flex w-[420px] shrink-0 flex-col gap-7 border-r border-border px-9 py-10 max-[900px]:w-full max-[900px]:gap-4 max-[900px]:border-b max-[900px]:border-r-0 max-[900px]:px-6 max-[900px]:py-6">
            <div className="flex flex-col gap-3.5">
              <Mark size={64} className="-m-1.5 self-start text-text max-[900px]:hidden" />
              <div className="flex items-end gap-2.5">
                {/* Static SVG bundled with the app (brand wordmark), never user content. */}
                <span aria-label="absinthe" role="img" className="block h-[38px] w-[118px] text-text" dangerouslySetInnerHTML={{ __html: wordmark }} />
                <span className="mb-[5px] text-xs text-text-muted">{version && `version ${version}`}</span>
              </div>
              <span className="text-sm text-text-muted max-[900px]:hidden">Code, distillé.</span>
            </div>
            <div className="flex flex-col gap-1">
              <button
                type="button"
                onClick={() => void openFolder()}
                className="flex h-10 items-center gap-3 rounded-[6px] pl-2.5 pr-2 text-[13.5px] hover:bg-surface-hover"
              >
                <FolderOpen size={16} strokeWidth={1.75} className="text-accent" />
                <span className="flex-1 text-left">Ouvrir un dossier</span>
                <span className="flex gap-[3px]">
                  <Kbd keys={[isMac ? "⌘" : "Ctrl"]} />
                  <Kbd keys={["O"]} />
                </span>
              </button>
              <button type="button" onClick={() => setCloning(true)} className="flex h-10 items-center gap-3 rounded-[6px] pl-2.5 pr-2 text-[13.5px] hover:bg-surface-hover">
                <GitBranch size={16} strokeWidth={1.75} className="text-text-muted" />
                <span className="flex-1 text-left">Cloner un dépôt</span>
              </button>
              <button type="button" onClick={() => setSsh(true)} className="flex h-10 items-center gap-3 rounded-[6px] pl-2.5 pr-2 text-[13.5px] hover:bg-surface-hover">
                <Server size={16} strokeWidth={1.75} className="text-text-muted" />
                <span className="flex-1 text-left">Se connecter en SSH</span>
              </button>
              <button type="button" onClick={() => setSettingsOpen(true)} className="flex h-10 items-center gap-3 rounded-[6px] pl-2.5 pr-2 text-[13.5px] hover:bg-surface-hover">
                <Settings size={16} strokeWidth={1.75} className="text-text-muted" />
                <span className="flex-1 text-left">Réglages</span>
                <span className="flex gap-[3px]">
                  <Kbd keys={[isMac ? "⌘" : "Ctrl"]} />
                  <Kbd keys={[","]} />
                </span>
              </button>
            </div>
            <div className="flex-1 max-[900px]:hidden" />
            <div className="flex items-center gap-2 whitespace-nowrap text-xs text-text-muted">
              <span className="flex-1" />
              <button type="button" onClick={() => void openUrl("https://github.com/seoloon").catch(() => {})} className="rounded-[6px] px-1 hover:text-text hover:underline">by Seoloon</button>
            </div>
          </section>

          {/* Right column */}
          <section className="flex min-w-0 flex-1 flex-col gap-4 p-7">
            <div className="flex items-center gap-2.5">
              <h2 className="flex-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Projets récents</h2>
              <label className="flex h-[30px] w-[220px] min-w-0 shrink items-center gap-2 rounded-md border border-border bg-surface-raised px-2.5 text-xs text-text-muted focus-within:border-accent">
                <Search size={14} strokeWidth={1.75} className="shrink-0" />
                <input
                  aria-label="Filtrer les projets"
                  placeholder="Filtrer"
                  value={filter}
                  onChange={(e) => setFilter(e.target.value)}
                  className="selectable min-w-0 flex-1 bg-transparent text-text outline-none placeholder:text-text-muted"
                />
              </label>
            </div>
            <div role="listbox" aria-label="Projets récents" className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-auto">
              {shown.length === 0 && (
                <p className="p-3 text-[13px] text-text-muted">{recent.length ? "Aucun projet ne correspond." : "Aucun projet récent. Ouvrez un dossier pour commencer."}</p>
              )}
              {shown.map((r) => {
                const on = selected === r.path;
                return (
                  <div key={r.path} className="group relative shrink-0">
                  <button
                    type="button"
                    role="option"
                    aria-selected={on}
                    onClick={() => setSelected(r.path)}
                    onDoubleClick={() => void open(r.path)}
                    onKeyDown={(e) => { if (e.key === "Delete") { e.preventDefault(); forget(r.path); } }}
                    onContextMenu={(e) => { e.preventDefault(); setSelected(r.path); menu.open(e, [{ type: "item", key: "forget", label: "Retirer des projets récents", icon: X, shortcut: "Suppr", onSelect: () => forget(r.path) }]); }}
                    className={`flex w-full items-center gap-3 rounded-[10px] px-3 py-2.5 text-left text-[13px] ${
                      on ? "bg-accent-muted outline outline-1 -outline-offset-1 outline-[color-mix(in_srgb,var(--color-accent)_35%,transparent)]" : "hover:bg-surface-hover"
                    }`}
                  >
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised text-xs font-semibold">{initials(r.name)}</span>
                    <span className="flex min-w-0 flex-1 flex-col gap-0.5 leading-tight">
                      <span className="flex items-center gap-1.5 truncate font-medium">{r.name}{sshAlias(r.path) && <span className="rounded border border-border px-1 text-[10px] font-normal uppercase text-text-muted">Distant</span>}</span>
                      <span className="truncate font-mono text-[11px] text-text-muted">{r.path}</span>
                    </span>
                    {overview[r.path]?.stack.length ? <span className="inline-flex h-[22px] shrink-0 items-center rounded-md border border-border bg-surface-raised px-2 text-[11px] text-text-muted">{overview[r.path].stack.join(" · ")}</span> : null}
                    <span className="min-w-[72px] shrink-0 whitespace-nowrap text-right text-xs text-text-muted group-hover:invisible">{overview[r.path]?.windows ? `${overview[r.path].windows} fenêtre${overview[r.path].windows > 1 ? "s" : ""}` : when(r.openedAt)}</span>
                  </button>
                  {/* Over the date on hover; the folder itself is never touched. */}
                  <Tooltip label="Retirer des projets récents" shortcut="Suppr">
                    <button type="button" aria-label={`Retirer ${r.name} des projets récents`} onClick={() => forget(r.path)} className="absolute right-2.5 top-1/2 flex size-6 -translate-y-1/2 items-center justify-center rounded-md text-text-muted opacity-0 hover:bg-surface-hover hover:text-text focus-visible:opacity-100 group-hover:opacity-100">
                      <X size={14} strokeWidth={1.75} />
                    </button>
                  </Tooltip>
                  </div>
                );
              })}
            </div>
            {selected && <DetectionCard name={recent.find((r) => r.path === selected)?.name ?? ""} found={found} />}
            <div className="flex items-center gap-3">
              <span className="flex-1" />
              <Segmented<"thisWindow" | "newWindow">
                ariaLabel="Où ouvrir le projet"
                value={target}
                onChange={setTarget}
                options={[{ value: "thisWindow", label: "Cette fenêtre" }, { value: "newWindow", label: "Nouvelle fenêtre" }]}
              />
              <Button variant="primary" size="sm" disabled={!selected} onClick={() => selected && void open(selected)}>Ouvrir le projet</Button>
            </div>
          </section>
        </div>
      </div>
      {menu.element}
      {ssh && <SshDialog windowLabel={windowLabel} onClose={() => setSsh(false)} onDone={(u) => { setSsh(false); void open(u); }} />}
      {cloning && <CloneDialog windowLabel={windowLabel} onClose={() => setCloning(false)} onDone={(p) => { setCloning(false); void open(p); }} />}
      {settingsOpen && (
        <AppModal onClose={() => setSettingsOpen(false)} labelledBy="home-settings-title" className="max-w-[760px] p-0">
          <div className="max-h-[90vh] w-[min(760px,calc(100vw-32px))] overflow-auto p-6">
            <h1 id="home-settings-title" className="pb-4 text-base font-semibold">Réglages</h1>
            <SettingsTabs tab={settingsTab} onTab={setSettingsTab} windowLabel={windowLabel} workspaceId={null} />
          </div>
        </AppModal>
      )}
    </div>
  );
}
