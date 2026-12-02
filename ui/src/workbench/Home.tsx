import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { FolderOpen, Search } from "lucide-react";
import { Backdrop, Button, Kbd, ListRow, SegmentedControl, TextField, useDialogs } from "@coresys/cscl-ui";
import { TitleBar } from "@coresys/cscl-ui/tauri";
import { Mark } from "../brand/Mark";
import wordmark from "../brand/wordmark.svg?raw";
import { core, type RecentProject } from "../lib/core";
import { setThemePref, subscribeTheme, themePref, type ThemePref } from "../lib/theme";
import { isMac } from "./keymap";
import { chooseAndOpenProject } from "./openProject";

const initials = (name: string) => {
  const words = name.split(/[\s._-]+/).filter(Boolean);
  return (words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2)).toUpperCase();
};

function when(openedAt: number): string {
  const days = Math.floor((Date.now() / 1000 - openedAt) / 86400);
  if (days <= 0) return "aujourd’hui";
  if (days === 1) return "hier";
  if (days < 7) return `il y a ${days} jours`;
  return new Date(openedAt * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
}

/** Window without a project (design jet-01, « Accueil »). Phase 1: open a folder or a recent project,
 * in this window or a new one; theme. Cloning, templates, SSH and project detection come later. */
export function Home({ windowLabel }: { windowLabel: string }) {
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [target, setTarget] = useState<"thisWindow" | "newWindow">("thisWindow");
  const theme = useSyncExternalStore(subscribeTheme, themePref);
  const dialogs = useDialogs();
  useEffect(() => void core.recentProjects().then((r) => { setRecent(r); setSelected(r[0]?.path ?? null); }), []);

  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return f ? recent.filter((r) => r.name.toLowerCase().includes(f) || r.path.toLowerCase().includes(f)) : recent;
  }, [filter, recent]);

  const open = async (path: string) => {
    try {
      await core.openProject(path, windowLabel, target);
    } catch (e) {
      await dialogs.confirm({ title: "Impossible d'ouvrir le projet", body: String(e), confirmLabel: "Fermer", destructive: false });
    }
  };

  return (
    <div className="relative isolate flex h-full flex-col bg-bg">
      <Backdrop variant="dots" tone="neutral" fade="center" animated={false} />
      <div className="flex items-stretch">
        <div data-tauri-drag-region className="m-3 mb-0 flex-1" />
        <TitleBar />
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center p-6">
        <div className="grid h-full max-h-[540px] w-full max-w-[880px] grid-cols-[minmax(0,5fr)_minmax(0,8fr)] overflow-hidden rounded-lg border border-border bg-surface shadow-float">
          <section className="flex flex-col gap-6 border-r border-border p-8">
            <div className="flex flex-col gap-3">
              <Mark size={44} className="text-text" />
              <div className="flex items-baseline gap-2.5">
                {/* Static SVG bundled with the app (brand wordmark), never user content. */}
                <span className="block h-8 w-[100px] text-text" dangerouslySetInnerHTML={{ __html: wordmark }} />
                <span className="text-xs text-text-muted">version 0.1 · Phase 1</span>
              </div>
              <p className="text-sm text-text-muted">Code, distillé.</p>
            </div>
            <button
              type="button"
              onClick={() => void chooseAndOpenProject(windowLabel, false, dialogs)}
              className="flex h-9 items-center gap-3 rounded-md px-2 text-sm hover:bg-surface-hover"
            >
              <FolderOpen size={16} strokeWidth={1.75} className="text-accent" />
              <span className="flex-1 text-left">Ouvrir un dossier</span>
              <Kbd keys={[isMac ? "⌘" : "Ctrl", "O"]} />
            </button>
            <div className="flex-1" />
            <div className="flex items-center gap-3 text-xs text-text-muted">
              Thème
              <SegmentedControl<ThemePref>
                ariaLabel="Thème"
                value={theme}
                onChange={setThemePref}
                options={[{ value: "dark", label: "Sombre" }, { value: "light", label: "Clair" }, { value: "system", label: "Système" }]}
              />
            </div>
          </section>
          <section className="flex min-h-0 flex-col gap-3 p-6">
            <div className="flex items-center gap-3">
              <h2 className="flex-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Projets récents</h2>
              <div className="w-56">
                <TextField aria-label="Filtrer les projets" placeholder="Filtrer" leadingIcon={Search} value={filter} onChange={(e) => setFilter(e.target.value)} />
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-auto">
              {shown.length === 0 && <p className="p-4 text-sm text-text-muted">{recent.length ? "Aucun projet ne correspond." : "Aucun projet récent. Ouvrez un dossier pour commencer."}</p>}
              {shown.map((r) => (
                <ListRow key={r.path} selected={selected === r.path} onClick={() => setSelected(r.path)} className="h-auto py-2">
                  <span className="flex min-w-0 flex-1 items-center gap-3" onDoubleClick={() => void open(r.path)}>
                    <span className="flex size-9 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised text-xs font-semibold">{initials(r.name)}</span>
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="truncate text-sm">{r.name}</span>
                      <span className="truncate font-mono text-xs text-text-muted">{r.path}</span>
                    </span>
                    <span className="shrink-0 pr-2 text-xs text-text-muted">{when(r.openedAt)}</span>
                  </span>
                </ListRow>
              ))}
            </div>
            <div className="flex items-center justify-end gap-3 border-t border-border pt-4">
              <SegmentedControl<"thisWindow" | "newWindow">
                ariaLabel="Où ouvrir le projet"
                value={target}
                onChange={setTarget}
                options={[{ value: "thisWindow", label: "Cette fenêtre" }, { value: "newWindow", label: "Nouvelle fenêtre" }]}
              />
              <Button variant="primary" disabled={!selected} onClick={() => selected && void open(selected)}>Ouvrir le projet</Button>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
