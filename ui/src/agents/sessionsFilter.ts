// The dashboard's sessions (jet-01 Agents, conception phase 4 §10): every project's sessions, filtered (« Toutes ·
// En attente · Actives »), grouped by project (this window's first), each with its badge and the line under its title.
// Pure: tested.
import type { SessionInfo } from "./agentsStore.ts";
import { commandOf } from "./conversation.ts";
import { tr, language } from "../lib/i18n.ts";

export type SessionsFilter = "all" | "waiting" | "active";

const closed = (s: SessionInfo) => s.state.state === "finished";

/** « En attente » (spec §10): a permission to answer, or proposals to review in a session not closed. */
export const isWaiting = (s: SessionInfo, files: number) => !closed(s) && (s.pendingPermissions.length > 0 || s.state.state === "permission" || files > 0);
/** « Actives »: working on a turn (a session waiting for the user counts as « En attente »). */
export const isActive = (s: SessionInfo) => s.state.state === "starting" || s.state.state === "running";

const keep = (f: SessionsFilter, s: SessionInfo, files: number) => f === "all" || (f === "waiting" ? isWaiting(s, files) : isActive(s));

export function countsOf(all: SessionInfo[], files: (id: string) => number): Record<SessionsFilter, number> {
  return { all: all.length, waiting: all.filter((s) => isWaiting(s, files(s.id))).length, active: all.filter(isActive).length };
}

/** A project root's folder name. */
export const projectName = (root: string) => root.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? root;
const sameRoot = (a: string, b: string) => a.replace(/[\\/]+$/, "").toLowerCase() === b.replace(/[\\/]+$/, "").toLowerCase();

export interface SessionGroup { project: string; name: string; sessions: SessionInfo[] }

/** The sessions `filter` keeps, by project: `here` (this window's) first, then by name; each in the core's order. */
export function groupsOf(all: SessionInfo[], filter: SessionsFilter, here: string, files: (id: string) => number): SessionGroup[] {
  const groups: SessionGroup[] = [];
  for (const s of all) {
    if (!keep(filter, s, files(s.id))) continue;
    const g = groups.find((x) => sameRoot(x.project, s.project));
    if (g) g.sessions.push(s);
    else groups.push({ project: s.project, name: projectName(s.project), sessions: [s] });
  }
  const rank = (g: SessionGroup) => (sameRoot(g.project, here) ? 0 : 1);
  return groups.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name, language));
}

export type BadgeTone = "warn" | "accent" | "danger" | "muted";
const BADGES: Partial<Record<SessionInfo["state"]["state"], { label: string; tone: BadgeTone }>> = {
  permission: { label: "Permission", tone: "warn" },
  starting: { label: tr("sessionsFilter.running"), tone: "accent" },
  running: { label: tr("sessionsFilter.running"), tone: "accent" },
  finished: { label: tr("sessionsFilter.finished"), tone: "muted" },
  error: { label: tr("sessionsFilter.error"), tone: "danger" },
  interrupted: { label: tr("sessionsFilter.interrupted"), tone: "danger" },
};
/** The row's badge (jet-01: PERMISSION, EN COURS, TERMINÉE, ERREUR); a ready session has none. */
export const stateBadge = (s: SessionInfo) => BADGES[s.state.state] ?? null;

const plural = (n: number, one: string, many: string) => `${n} ${n > 1 ? many : one}`;

/** The line under the title (jet-01): the agent, then what needs the user first (« cargo test en attente », « 4 fichiers
 * à relire »), what went wrong, « autre fenêtre » for another project's session, then the progress. */
export function subtitleOf(s: SessionInfo, files: number, here: string, agentName: (id: string) => string): string {
  const p = s.pendingPermissions[0]?.toolCall;
  const st = s.state;
  const what = p ? `${commandOf(p.rawInput) ?? p.title ?? "permission"} en attente`
    : files > 0 ? plural(files, tr("sessionsFilter.file_to_review"), tr("sessionsFilter.files_to_review"))
    : st.state === "error" ? st.message
    : st.state === "interrupted" ? st.reason
    : !sameRoot(s.project, here) ? tr("sessionsFilter.other_window")
    : (st.state === "running" || st.state === "starting") && s.planProgress ? tr("sessionsFilter.steps", { value: s.planProgress[0], value2: s.planProgress[1] })
    : st.state === "running" ? st.tool ?? tr("sessionsFilter.working")
    : st.state === "starting" ? tr("sessionsFilter.starting")
    : st.state === "finished" ? tr("status.closed")
    : st.state === "permission" ? tr("status.permission_waiting")
    : tr("sessionsFilter.ready");
  return `${agentName(s.agent)} · ${what}`;
}
