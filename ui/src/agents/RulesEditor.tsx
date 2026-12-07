import { useCallback, useEffect, useState } from "react";
import { Plus, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { TextField } from "@coresys/cscl-ui";
import { useFail } from "../lib/clipboard";
import { tr } from "../lib/i18n.ts";

export interface Rule { kind: string; pattern: string; verdict: "always" | "ask" | "never"; scope: "global" | "project" }
interface Rules { shipped: Rule[]; global: Rule[]; project: Rule[] }

const VERDICT = { always: [tr("rulesEditor.always"), "text-accent border-[color-mix(in_srgb,var(--color-accent)_55%,transparent)] bg-accent-muted"], ask: [tr("rulesEditor.ask"), "text-accent-2 border-[color-mix(in_srgb,var(--color-accent-2)_55%,transparent)] bg-[color-mix(in_srgb,var(--color-accent-2)_14%,transparent)]"], never: [tr("rulesEditor.never"), "text-danger border-[color-mix(in_srgb,var(--color-danger)_55%,transparent)] bg-[color-mix(in_srgb,var(--color-danger)_14%,transparent)]"] } as const;
const KINDS: [string, string][] = [["execute", tr("rulesEditor.command")], ["edit", tr("rulesEditor.edit")], ["read", tr("rulesEditor.read")], ["delete", tr("rulesEditor.delete")], ["fetch", tr("rulesEditor.network")]];
const field = "h-7 min-w-[110px] flex-1 rounded-md border border-border bg-surface-raised px-1.5 text-[12px] text-text";

/** « Règles » (jet-01 Agents): what the IDE answers before a card is shown. A shipped rule is read-only; the project's
 * and the global ones are added and removed here. « Jamais » holds against « Toujours » and against modes; it is a
 * guard, not a sandbox (an agent can write a command the pattern does not match). */
export function RulesEditor({ workspace }: { workspace: number }) {
  const fail = useFail();
  const [rules, setRules] = useState<Rules | null>(null);
  const [kind, setKind] = useState("execute");
  const [pattern, setPattern] = useState("");
  const [verdict, setVerdict] = useState<Rule["verdict"]>("ask");
  const [scope, setScope] = useState<Rule["scope"]>("project");
  const load = useCallback(() => invoke<Rules>("agent_rules_get", { workspace }).then(setRules, fail), [workspace, fail]);
  useEffect(() => void load(), [load]);

  const save = (s: Rule["scope"], list: Rule[]) =>
    invoke("agent_rules_set", { workspace: s === "project" ? workspace : null, list }).then(load, fail);
  const add = () => {
    const p = pattern.trim();
    if (!p || !rules) return;
    void save(scope, [...(scope === "project" ? rules.project : rules.global), { kind, pattern: p, verdict, scope }]).then(() => setPattern(""));
  };
  const remove = (r: Rule) => rules && void save(r.scope, (r.scope === "project" ? rules.project : rules.global).filter((x) => x !== r));
  // The global file starts as the shipped rules: those are shown once. One line per answer, as in the design.
  const same = (a: Rule, b: Rule) => a.kind === b.kind && a.pattern === b.pattern && a.verdict === b.verdict;
  const all = rules
    ? ([...rules.project, ...rules.global.filter((g) => !rules.shipped.some((r) => same(r, g))), ...rules.shipped.map((r) => ({ ...r, locked: true }))] as (Rule & { locked?: boolean })[])
    : [];
  const verdicts = (["always", "ask", "never"] as const).filter((v) => all.some((r) => r.verdict === v));

  return (
    <div className="flex flex-col gap-2">
      {rules === null && <span className="text-xs text-text-muted">{tr("rulesEditor.loading")}</span>}
      {verdicts.map((v) => (
        <div key={v} className="flex items-start gap-2 text-[12.5px]">
          <span className={`mt-0.5 shrink-0 rounded-full border px-2 py-[1px] text-[10px] font-semibold uppercase ${VERDICT[v][1]}`}>{VERDICT[v][0]}</span>
          <span className="flex min-w-0 flex-1 flex-wrap gap-x-2 gap-y-1 font-mono">
            {all.filter((r) => r.verdict === v).map((r, i) => (
              <span key={i} className="inline-flex items-center gap-1" title={r.locked ? tr("rulesEditor.rule_shipped_with_the_ide") : r.scope === "project" ? tr("rulesEditor.rule_of_this_project") : tr("rulesEditor.global_rule")}>
                {r.pattern}
                {!r.locked && <button type="button" aria-label={tr("rulesEditor.delete_rule", { pattern: r.pattern })} onClick={() => remove(r)} className="text-text-muted hover:text-danger"><X size={12} strokeWidth={1.75} /></button>}
              </span>
            ))}
          </span>
        </div>
      ))}
      <div className="flex flex-col gap-2 border-t border-border pt-3">
        <div className="flex flex-wrap gap-2">
          <select aria-label={tr("rulesEditor.action_type")} value={kind} onChange={(e) => setKind(e.target.value)} className={field}>{KINDS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select>
          <select aria-label={tr("rulesEditor.answer")} value={verdict} onChange={(e) => setVerdict(e.target.value as Rule["verdict"])} className={field}>{(["always", "ask", "never"] as const).map((v) => <option key={v} value={v}>{VERDICT[v][0]}</option>)}</select>
          <select aria-label={tr("rulesEditor.scope")} value={scope} onChange={(e) => setScope(e.target.value as Rule["scope"])} className={field}><option value="project">{tr("rulesEditor.project")}</option><option value="global">Global</option></select>
        </div>
        <TextField aria-label={tr("rulesEditor.rule_pattern")} mono placeholder={kind === "execute" ? "cargo test * · git push" : "src/**/*.rs"} value={pattern} onChange={(e) => setPattern(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        <div className="flex items-center gap-2">
          <button type="button" aria-label={tr("rulesEditor.add_rule")} disabled={!pattern.trim()} onClick={add} className="ml-auto inline-flex h-7 items-center gap-1 rounded-lg border border-border bg-surface-raised px-2 text-[12px] hover:bg-surface-hover disabled:opacity-50"><Plus size={14} strokeWidth={1.75} />{tr("rulesEditor.add")}</button>
        </div>
      </div>
    </div>
  );
}
