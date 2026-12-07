import { Search } from "lucide-react";
import type { HomeFound } from "../../lib/core";
import { tr } from "../../lib/i18n.ts";

const col = "flex min-w-0 flex-col gap-1.5";
const head = "text-[11.5px] text-text-muted";

/** « Ce que j'ai détecté dans … »: stack, scripts and services read from the project's manifests. Nothing is written
 * in the project. `null`: the project could not be read (moved, deleted). */
export function DetectionCard({ name, found }: { name: string; found: HomeFound | null }) {
  if (!found) return null;
  const { profile: p } = found;
  const pm = p.packageManagers.find((m) => m.kind !== "cargo")?.kind ?? p.packageManagers[0]?.kind;
  const stack = p.technologies.filter((t) => t.id !== "compose");
  const rows = [stack.slice(0, 2), stack.slice(2, 4), stack.slice(4, 6)].filter((r) => r.length).map((r) => r.map((t) => (t.version && !["next", "react", "rust"].includes(t.id) ? `${t.label} ${t.version}` : t.label)).join(" · "));
  const names = p.scripts.slice(0, 8).map((s) => s.label.split(":").pop() ?? s.label);
  return (
    <div className="flex flex-col gap-3.5 rounded-[10px] border border-border bg-surface-raised p-[18px]">
      <div className="flex items-center gap-2.5">
        <Search size={16} strokeWidth={1.75} className="text-accent" />
        <span className="flex-1 truncate font-semibold">{tr("detectionCard.what_i_detected_in")}{" "}{name}</span>
        <span className="text-xs text-text-muted">{tr("detectionCard.analyzed_in")}{" "}{found.ms} ms</span>
      </div>
      <div className="grid grid-cols-3 gap-3.5 text-[12.5px]">
        <div className={col}><span className={head}>{tr("detectionCard.stack")}</span>{rows.length ? rows.map((r) => <span key={r}>{r}</span>) : <span className="text-text-muted">—</span>}</div>
        <div className={col}><span className={head}>Scripts{pm ? ` (${pm})` : ""}</span>{names.length ? <span className="font-mono text-[12px]">{names.join(" · ")}</span> : <span className="text-text-muted">—</span>}</div>
        <div className={col}>
          <span className={head}>Services</span>
          {p.services.length ? p.services.slice(0, 3).map((s) => <span key={s.name}>{s.name}{s.image ? ` (${s.image.split(":")[0]})` : ""}</span>) : <span className="text-text-muted">—</span>}
          {found.dockerRunning === false && <span className="text-accent-2">{tr("detectionCard.docker_is_not_running")}</span>}
        </div>
      </div>
      {p.warnings.length > 0 && <p className="text-[12px] text-accent-2">{p.warnings[0]}</p>}
    </div>
  );
}
