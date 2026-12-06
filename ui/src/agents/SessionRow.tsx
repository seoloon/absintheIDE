import { agentBadge, agentName, type SessionInfo } from "./agentsStore";
import { stateBadge, subtitleOf, type BadgeTone } from "./sessionsFilter";

const TONE: Record<BadgeTone, string> = {
  warn: "border-[color-mix(in_srgb,var(--color-accent-2)_55%,transparent)] text-accent-2 bg-[color-mix(in_srgb,var(--color-accent-2)_14%,transparent)]",
  accent: "border-[color-mix(in_srgb,var(--color-accent)_55%,transparent)] text-accent bg-accent-muted",
  danger: "border-[color-mix(in_srgb,var(--color-danger)_55%,transparent)] text-danger bg-[color-mix(in_srgb,var(--color-danger)_14%,transparent)]",
  muted: "border-border text-text-muted",
};

/** A session of the dashboard (jet-01 Agents): the agent's badge, the title, « Agent · état », and the state badge
 * (PERMISSION, EN COURS, TERMINÉE, ERREUR). `on`: the session the conversation shows. */
export function SessionRow({ s, files, here, on, onOpen, onMenu }: {
  s: SessionInfo; files: number; here: string; on: boolean;
  onOpen: () => void; onMenu: (e: React.MouseEvent) => void;
}) {
  const badge = stateBadge(s);
  return (
    <button
      type="button"
      onClick={onOpen}
      onContextMenu={onMenu}
      aria-current={on}
      className={`flex w-full items-center gap-2.5 rounded-[10px] px-2.5 py-2 text-left ${on ? "bg-accent-muted" : "hover:bg-surface-hover"}`}
    >
      <span title={agentName(s.agent)} className="inline-flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-surface-raised font-mono text-[12px] font-semibold text-text">
        {agentBadge(s.agent)}
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate text-[14px] font-medium text-text" title={s.title}>{s.title === "Nouvelle session" ? agentName(s.agent) : s.title}</span>
          {badge && <span className={`shrink-0 rounded-full border px-2 py-[1px] text-[10px] font-semibold uppercase tracking-[0.04em] ${TONE[badge.tone]}`}>{badge.label}</span>}
        </span>
        <span className="truncate text-[12px] text-text-muted">{subtitleOf(s, files, here, agentName)}</span>
      </span>
    </button>
  );
}
