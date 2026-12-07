import { Check, Circle, Clock } from "lucide-react";
import { baseName } from "../lib/paths";
import type { PlanEntry } from "./conversation";
import type { FileSummary } from "./agentsStore";
import { tr } from "../lib/i18n.ts";

const STATUS: Record<string, { icon: typeof Check; tone: string }> = {
  completed: { icon: Check, tone: "text-accent" },
  in_progress: { icon: Clock, tone: "text-accent-2" },
  pending: { icon: Circle, tone: "text-text-muted" },
};

/** The conversation's right column (jet-01 Agents): « PLAN · 3/5 » (done steps struck through, the current one with a
 * clock), « MODIFICATIONS » (a line per file, +added −removed) and « Relire le diff » (the first file's diff). Nothing
 * is shown for a part the session does not have. */
export function PlanColumn({ plan, files, onReview }: { plan: PlanEntry[]; files: FileSummary[]; onReview: () => void }) {
  const done = plan.filter((p) => p.status === "completed").length;
  return (
    <aside className="flex w-[260px] shrink-0 flex-col gap-5 overflow-auto border-l border-border p-4" aria-label={tr("planColumn.plan_and_changes")}>
      {plan.length > 0 && (
        <section>
          <h3 className="pb-2 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Plan · {done}/{plan.length}</h3>
          <ul className="flex flex-col gap-2">
            {plan.map((p, i) => {
              const { icon: Icon, tone } = STATUS[p.status] ?? STATUS.pending;
              return (
                <li key={i} className={`flex items-start gap-2 text-[13px] ${p.status === "completed" ? "text-text-muted line-through" : ""}`}>
                  <Icon size={15} strokeWidth={1.75} className={`mt-0.5 shrink-0 ${tone}`} />
                  <span className="min-w-0 break-words">{p.content}</span>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {files.length > 0 && (
        <section className="border-t border-border pt-4">
          <h3 className="pb-2 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("planColumn.changes")}</h3>
          <ul className="flex flex-col gap-1.5">
            {files.map((f) => (
              <li key={f.path} className="flex items-center gap-2 font-mono text-[12px]" title={f.path}>
                <span className="min-w-0 flex-1 truncate">{baseName(f.path)}</span>
                {f.added > 0 && <span className="text-accent">+{f.added}</span>}
                {f.removed > 0 && <span className="text-danger">−{f.removed}</span>}
              </li>
            ))}
          </ul>
          <button type="button" onClick={onReview} className="mt-3 inline-flex h-8 w-full items-center justify-center rounded-lg border border-border bg-surface-raised text-[13px] font-medium hover:bg-surface-hover">{tr("planColumn.review_diff")}</button>
        </section>
      )}
    </aside>
  );
}
