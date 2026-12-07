// « Historique »: what the rows show (relative dates, the graph's lines, the filter) and the pull request card's texts.
import type { GitCommit, GraphRow, PullRequest } from "../lib/core";
import { tr, language } from "../lib/i18n.ts";

/** A row's height (jet-01 Git: 6 px padding around the subject and its line) and the lanes' spacing. */
export const ROW = 46;
export const LANE = 14;
/** Commits read per page, and at most per `git_log` call (the core's `MAX_LOG_PAGE`). */
export const PAGE = 500;
const MAX = 5000;
/** A reload reads as many commits as were shown, by whole pages and bounded (the list keeps its scroll). */
export const reloadLimit = (loaded: number) => Math.min(MAX, Math.max(PAGE, Math.ceil(loaded / PAGE) * PAGE));
/** The lanes' colors (accent, then the syntax hues), by `GraphRow.color` modulo their number. */
export const GRAPH_COLORS = [
  "var(--color-accent)", "var(--absinthe-syntax-type)", "var(--absinthe-syntax-keyword)", "var(--absinthe-syntax-function)",
  "var(--absinthe-syntax-macro)", "var(--absinthe-syntax-number)", "var(--absinthe-syntax-string)",
];
export const laneColor = (color: number) => GRAPH_COLORS[color % GRAPH_COLORS.length];
export const laneX = (lane: number) => 10 + lane * LANE;

/** An edge from `(x0, y0)` to `(x1, y0 + ROW)`: a merge bends as it leaves its commit, a branch as it reaches the
 * commit it forked from; a lane going on is straight. */
export function edgePath(from: number, to: number, kind: GraphRow["edges"][number]["kind"], y0: number): string {
  const [x0, x1, y1, h] = [laneX(from), laneX(to), y0 + ROW, ROW / 2];
  if (x0 === x1) return `M${x0} ${y0}V${y1}`;
  if (kind === "merge") return `M${x0} ${y0}C${x0} ${y0 + h / 2} ${x1} ${y0 + h / 2} ${x1} ${y0 + h}V${y1}`;
  return `M${x0} ${y0}V${y1 - h}C${x0} ${y1 - h / 2} ${x1} ${y1 - h / 2} ${x1} ${y1}`;
}

/** Lanes the graph column needs for `rows` (capped: a wider history is cut on the right). */
export function lanesOf(rows: GraphRow[]): number {
  let max = 0;
  for (const r of rows) {
    max = Math.max(max, r.lane);
    for (const e of r.edges) max = Math.max(max, e.fromLane, e.toLane);
  }
  return Math.min(max + 1, 16);
}

const DAY = 86_400;

/** jet-01: « à l’instant », « 12 min », « 3 h » (today), « hier », « lun. » (this week), « 12 nov. », « 12 nov. 2025 ». */
export function relativeDate(time: number, now: number): string {
  const ago = now - time;
  if (ago < 60) return tr("history.just_now");
  if (ago < 3600) return `${Math.floor(ago / 60)} min`;
  const [d, today] = [new Date(time * 1000), new Date(now * 1000)];
  const midnight = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime() / 1000;
  if (time >= midnight) return `${Math.floor(ago / 3600)} h`;
  if (time >= midnight - DAY) return tr("history.yesterday");
  if (time >= midnight - 6 * DAY) return new Intl.DateTimeFormat(language, { weekday: "short" }).format(d);
  const sameYear = d.getFullYear() === today.getFullYear();
  return new Intl.DateTimeFormat(language, sameYear ? { day: "numeric", month: "short" } : { day: "numeric", month: "short", year: "numeric" }).format(d);
}

/** The filter: subject or author (any case), or the start of the hash. */
export function matches(c: GitCommit, query: string): boolean {
  const q = query.trim().toLowerCase();
  return !q || c.subject.toLowerCase().includes(q) || c.author.toLowerCase().includes(q) || c.oid.startsWith(q);
}

const plural = (n: number, one: string, many: string) => `${n} ${n > 1 ? many : one}`;

/** « 2 vérifications passées », « 1 vérification échouée · 3 en cours ». */
export function checksText({ passed, failed, pending }: PullRequest["checks"]): string {
  const parts = [
    failed > 0 && plural(failed, tr("history.check_failed"), tr("history.checks_failed")),
    passed > 0 && plural(passed, tr("history.check_passed"), tr("history.checks_passed")),
    pending > 0 && `${pending} en cours`,
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : tr("history.no_check");
}

/** « BROUILLON #12 », « OUVERTE #12 », « FUSIONNÉE #12 », « FERMÉE #12 ». */
export function prBadge(pr: PullRequest): string {
  const state = pr.state === "MERGED" ? tr("history.merged") : pr.state === "CLOSED" ? tr("history.closed") : pr.draft ? tr("history.draft") : tr("history.open");
  return `${state} #${pr.number}`;
}

/** The exact command « Créer une pull request » runs (the description goes to its input). */
export function prCreateCommand(title: string, base: string, draft: boolean): string {
  const q = (s: string) => (/^[\w./:@+-]+$/.test(s) ? s : `"${s.replace(/(["\\$`])/g, "\\$1")}"`);
  return `gh pr create --title ${q(title.trim())} --body-file - --base ${q(base.trim())}${draft ? " --draft" : ""}`;
}

/** `https://github.com/o/r` → `github.com/o/r`. */
export const repoLabel = (web: string) => web.replace(/^https?:\/\//, "");
/** « Ouvrir sur GitHub », or the forge's host. */
export const forgeName = (web: string) => (/^https?:\/\/github\.com\//.test(web) ? "GitHub" : new URL(web).host);
