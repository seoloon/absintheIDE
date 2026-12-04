import { useRef, useState } from "react";
import { TriangleAlert, Check, Download } from "lucide-react";
import { Popover, useDialogs } from "@coresys/cscl-ui";
import { core, type ToolHint } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { useProject } from "./projectStore";
import { chips } from "./runConfigs";

const heading = "text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted";
const pre = "selectable whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text";

/** « Projet détecté » at the foot of the explorer (jet-01 Palette: `Rust 1.91` `Tauri 2` `React · Vite` `pnpm`). A
 * click shows the detail: technologies, package managers, services, warnings, and the recommended tools that are
 * missing, each with its install command (confirmed, then typed in a visible terminal). */
export function DetectedProject() {
  const { profile } = useProject();
  const { windowLabel, dock } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const list = chips(profile);
  if (!profile || (!list.length && !profile.warnings.length)) return null;
  const missing = profile.recommendedTools.filter((t) => !t.present);
  const issues = missing.length + profile.warnings.length;

  const install = async (t: ToolHint) => {
    setOpen(false);
    const ok = await dialogs.confirm({
      title: `Installer ${t.label} ?`,
      body: (
        <div className="flex flex-col gap-2">
          <span>Cette commande sera tapée dans un nouveau terminal du projet :</span>
          <pre className={pre}>{t.install}</pre>
          <span className="text-text-muted">Elle installe l’outil sur votre système (hors du projet).</span>
        </div>
      ),
      confirmLabel: "Installer",
      destructive: false,
    });
    if (ok !== true) return;
    const panel = await core.toolInstall(windowLabel, t.id);
    dock?.getPanel(panel.id)?.api.setActive();
  };

  return (
    <div className="flex shrink-0 flex-col gap-2 border-t border-border px-3 pb-3 pt-2.5">
      <div className={`flex items-center ${heading}`}>
        <span className="flex-1">Projet détecté</span>
        {issues > 0 && (
          <span className="flex items-center gap-1 normal-case tracking-normal text-accent-2" aria-label={`${issues} point(s) à voir`}>
            <TriangleAlert size={12} strokeWidth={1.75} />{issues}
          </span>
        )}
      </div>
      <button
        ref={anchor}
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-label="Détails du projet détecté"
        aria-expanded={open}
        className="-m-1 flex flex-wrap gap-1.5 rounded-md p-1 text-left hover:bg-surface-hover"
      >
        {list.map((c) => (
          <span key={c.id} className="inline-flex h-[22px] items-center gap-[5px] whitespace-nowrap rounded-[6px] border border-border bg-surface-raised px-2 text-[11px] text-text-muted">
            <span className="size-1.5 shrink-0 rounded-full" style={{ background: c.color }} />
            {c.label}
          </span>
        ))}
      </button>
      <Popover open={open} onClose={() => setOpen(false)} anchorRef={anchor} align="start" ariaLabel="Projet détecté" className="w-[340px]">
        <div className="flex max-h-[60vh] flex-col gap-3 overflow-auto p-3 text-[12.5px] text-text">
          <section className="flex flex-col gap-1">
            <span className={heading}>Technologies</span>
            <span>{profile.technologies.map((t) => (t.version ? `${t.label} ${t.version}` : t.label)).join(" · ") || "—"}</span>
          </section>
          {profile.packageManagers.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>Gestionnaires</span>
              {profile.packageManagers.map((m) => (
                <span key={`${m.kind}:${m.dir}`} className="flex gap-2">
                  <span>{m.kind}</span>
                  <span className="truncate font-mono text-[11.5px] text-text-muted">{m.dir || "racine"}{m.lockfile ? ` · ${m.lockfile}` : ""}</span>
                </span>
              ))}
            </section>
          )}
          {profile.services.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>Services (Docker Compose)</span>
              {profile.services.map((s) => (
                <span key={s.name} className="flex gap-2"><span>{s.name}</span><span className="font-mono text-[11.5px] text-text-muted">{s.image ?? "construit localement"}</span></span>
              ))}
            </section>
          )}
          {profile.recommendedTools.length > 0 && (
            <section className="flex flex-col gap-1.5">
              <span className={heading}>Outils recommandés</span>
              {profile.recommendedTools.map((t) => (
                <div key={t.id} className="flex flex-col gap-1">
                  <span className="flex items-center gap-2">
                    {t.present ? <Check size={14} strokeWidth={1.75} className="text-accent" /> : <TriangleAlert size={14} strokeWidth={1.75} className="text-accent-2" />}
                    <span className="flex-1">{t.label}</span>
                    <span className="text-[11.5px] text-text-muted">{t.present ? "présent" : "manquant"}</span>
                  </span>
                  {!t.present && t.install && (
                    <span className="flex items-center gap-2 pl-6">
                      <code className="selectable min-w-0 flex-1 truncate font-mono text-[11.5px] text-text-muted" title={t.install}>{t.install}</code>
                      <button type="button" onClick={() => void install(t).catch(fail)} className="flex h-6 shrink-0 items-center gap-1 rounded-md border border-border px-2 text-[11.5px] hover:bg-surface-hover">
                        <Download size={12} strokeWidth={1.75} />Installer…
                      </button>
                    </span>
                  )}
                </div>
              ))}
            </section>
          )}
          {profile.warnings.length > 0 && (
            <section className="flex flex-col gap-1">
              <span className={heading}>Avertissements</span>
              {profile.warnings.map((w) => (
                <span key={w} className="flex gap-2 text-accent-2"><TriangleAlert size={14} strokeWidth={1.75} className="mt-0.5 shrink-0" /><span>{w}</span></span>
              ))}
            </section>
          )}
          <span className="text-[11.5px] text-text-muted">{profile.scripts.length} script(s) détecté(s) : à choisir dans la barre de titre (▶ pour exécuter).</span>
        </div>
      </Popover>
    </div>
  );
}
