// The window's view of its project's agent sessions (conception phase 4 §3, §9): the core's states
// (`agentSessionState`), conversations (`agentSession`, 50 ms batches) and proposals (`agentChanges`). The core holds
// the sessions and their pending permissions: every window of the project gets the same events, so a card shows in
// each of them and can be answered from any. One project per window: one store per window. `reduce` is pure (tested).
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { addEntries, EMPTY, prependHistory, type Conversation, type Entry, type ToolCall } from "./conversation.ts";
import type { Chip } from "./contextChips.ts";
import type { ProposalFile } from "../lib/core.ts";

export type SessionState =
  | { state: "starting" } | { state: "ready" } | { state: "running"; tool: string | null } | { state: "permission" }
  | { state: "finished" } | { state: "interrupted"; reason: string } | { state: "error"; message: string };
export interface PermissionOption { optionId: string; name: string; kind: string }
/** A permission waiting for the user (`absinthe_agents::session::PendingPermission`). `allowOnce: false`: only
 * « Refuser » can be answered; `canAlways`: one simple command or one path, a project rule can be made of it. */
export interface PendingPermission { request: unknown; toolCall: ToolCall; options: PermissionOption[]; canAlways: boolean; allowOnce: boolean }
export interface SessionMode { id: string; name: string; description?: string }
export interface SessionInfo {
  id: string; workspace: number; project: string; agent: string; title: string; state: SessionState;
  copy: { root: string; kind: { type: "worktree"; branch: string | null; headOid: string } | { type: "folder" } };
  planProgress: [number, number] | null; pendingPermissions: PendingPermission[]; filesToReview: number; memoryBytes: number;
  /** Milliseconds since the epoch. */
  created: number; lastActive: number;
  pid: number | null; agentSession: string | null; resumable: boolean;
  modes: { currentModeId: string; availableModes: SessionMode[] } | null;
}
export interface FileSummary { path: string; status: "modified" | "created" | "deleted" | "renamed" | "binary"; added: number; removed: number; conflicts: number }
/** An agent of the table (`agents_specs`). */
export interface AgentSpec { id: string; name: string; badge: string }

export type AgentEvent =
  | { type: "agentSessionState"; info: SessionInfo }
  | { type: "agentSession"; session: string; events: unknown[] }
  | { type: "agentChanges"; session: string; files: FileSummary[] }
  | { type: "agentSessionRemoved"; session: string };

export interface AgentsState {
  /** The project root (canonical, as the core gives it): workspace ids are reused across runs, roots are not. */
  project: string;
  /** This project's sessions, oldest first. */
  sessions: SessionInfo[];
  /** By session: what the panel shows (once its history was read, or from its start). */
  conversations: Record<string, Conversation>;
  /** Entries of a session whose history is not read yet. */
  waiting: Record<string, Entry[]>;
  /** Sessions that existed when the window started: their history is read first. `null`: not known yet (everything
   * waits). */
  listed: string[] | null;
  changes: Record<string, FileSummary[]>;
  /** Every project's sessions (the dashboard's list): the core sends every window every session's state. */
  all: SessionInfo[];
}

export const emptyState = (project: string, listed: string[] | null = []): AgentsState =>
  ({ project, sessions: [], conversations: {}, waiting: {}, listed, changes: {}, all: [] });

const ended = (s: SessionInfo) => s.state.state === "finished";

export function reduce(s: AgentsState, e: AgentEvent): AgentsState {
  switch (e.type) {
    case "agentSessionState": {
      s = { ...s, all: s.all.some((x) => x.id === e.info.id) ? s.all.map((x) => (x.id === e.info.id ? e.info : x)) : [...s.all, e.info] };
      if (e.info.project !== s.project) return s;
      const sessions = s.sessions.some((x) => x.id === e.info.id) ? s.sessions.map((x) => (x.id === e.info.id ? e.info : x)) : [...s.sessions, e.info];
      // Started after this window: its whole conversation came live (entries can come before its first state).
      if (s.conversations[e.info.id] || !s.listed || s.listed.includes(e.info.id)) return { ...s, sessions };
      const { [e.info.id]: entries = [], ...waiting } = s.waiting;
      return { ...s, sessions, waiting, conversations: { ...s.conversations, [e.info.id]: addEntries(EMPTY, entries) } };
    }
    case "agentSession": {
      const entries = e.events as Entry[];
      const c = s.conversations[e.session];
      if (c) return { ...s, conversations: { ...s.conversations, [e.session]: addEntries(c, entries) } };
      // shortcut: other projects' sessions wait here too (2000 entries at most each); drop them if a window is
      // measured holding much.
      return { ...s, waiting: { ...s.waiting, [e.session]: [...(s.waiting[e.session] ?? []), ...entries].slice(-2000) } };
    }
    case "agentSessionRemoved": {
      const { [e.session]: _c, ...conversations } = s.conversations;
      const { [e.session]: _w, ...waiting } = s.waiting;
      const { [e.session]: _f, ...changes } = s.changes;
      return { ...s, all: s.all.filter((x) => x.id !== e.session), sessions: s.sessions.filter((x) => x.id !== e.session), conversations, waiting, changes };
    }
    case "agentChanges":
      return s.sessions.some((x) => x.id === e.session) ? { ...s, changes: { ...s.changes, [e.session]: e.files } } : s;
  }
}

/** The session's history read (`session_history`, newest page): then the entries that came after it. Its last line
 * may be a message still growing: it holds its first `parts` chunks, the live chunks from `part` = `parts` on are
 * added (the core numbers both). */
export function historyLoaded(s: AgentsState, id: string, lines: Entry[]): AgentsState {
  const read = addEntries(EMPTY, lines);
  const last = lines[lines.length - 1];
  const parts = last?.type === "event" && last.seq === read.lastSeq ? last.parts : undefined;
  const after = (s.waiting[id] ?? []).filter((e) => e.seq > read.lastSeq || (e.seq === read.lastSeq && parts !== undefined && e.type === "event" && (e.part ?? 0) >= parts));
  const { [id]: _, ...waiting } = s.waiting;
  return { ...s, waiting, conversations: { ...s.conversations, [id]: { ...addEntries(read, after), older: read.older || (lines.length >= HISTORY_PAGE && lines[0].type !== "older") } } };
}

export const HISTORY_PAGE = 200;

/** The ids `proposals_apply` / `proposals_reject` take for a file: a text's blocks (`conflicts` too, or not), a whole
 * file's id. */
export function idsOf(f: ProposalFile, conflicts: boolean): string[] {
  const p = f.proposal;
  if (!p) return [];
  if (p.kind === "text") return p.hunks.filter((h) => conflicts || !h.conflict).map((h) => h.id);
  if (p.kind === "binary" && p.conflict && !conflicts) return [];
  return [p.id];
}


/** Permissions waiting in the project's sessions, oldest session first. */
export const pendingPermissions = (s: AgentsState) =>
  s.sessions.flatMap((session) => session.pendingPermissions.map((permission) => ({ session, permission })));

/** Files to review: the live proposals (`agentChanges`), else the count of the last turn. */
export const filesToReview = (s: AgentsState, id: string) => s.changes[id]?.length ?? s.sessions.find((x) => x.id === id)?.filesToReview ?? 0;

/** The Agents icon's badge: permissions waiting and files to review in the project's open sessions. */
export const badgeCount = (s: AgentsState) =>
  pendingPermissions(s).length + s.sessions.filter((x) => !ended(x)).reduce((n, x) => n + filesToReview(s, x.id), 0);

/** The sessions the panel shows as tabs (closed ones are in the dashboard's history). */
export const openSessions = (s: AgentsState) => s.sessions.filter((x) => !ended(x));

// ---- The window's store ----

let state = emptyState("");
let specs: AgentSpec[] = [];
const watchers = new Set<() => void>();
const loading = new Set<string>();

/** Whether `next` changes what a panel shows: entries only kept waiting (another project's session, a history not
 * read yet) do not, so they cost no render. */
export const shownChanged = (a: AgentsState, b: AgentsState) =>
  a.project !== b.project || a.sessions !== b.sessions || a.all !== b.all || a.conversations !== b.conversations || a.changes !== b.changes || a.listed !== b.listed;

function set(next: AgentsState) {
  const shown = shownChanged(state, next);
  state = next;
  if (shown) notify();
}

/** Follows the core's sessions of the project at `root` for this window (from the `core` events it gets). */
export function bindAgents(listen: (handler: (e: { type: string }) => void) => Promise<() => void>, root: string): () => void {
  state = emptyState(root, null);
  selected = null;
  loading.clear();
  const off = listen((e) => {
    if (e.type === "agentSessionState" || e.type === "agentSession" || e.type === "agentChanges" || e.type === "agentSessionRemoved") {
      if (e.type === "agentSessionRemoved") {
        // A deleted session cannot stay the one the panels show.
        const id = (e as unknown as { session: string }).session;
        loading.delete(id);
        if (selected === id) { selected = null; notify(); }
      }
      set(reduce(state, e as AgentEvent));
    }
  });
  void off.then(async () => {
    const [list, table] = await Promise.all([invoke<SessionInfo[]>("sessions_list").catch(() => [] as SessionInfo[]), invoke<AgentSpec[]>("agents_specs").catch(() => [])]);
    specs = table;
    notify();
    const mine = list.filter((x) => x.project === root);
    let next: AgentsState = { ...state, listed: mine.map((x) => x.id), all: list };
    for (const info of mine) next = reduce(next, { type: "agentSessionState", info });
    set(next);
    for (const info of mine) if (!ended(info)) void invoke<string[]>("proposals_list", { session: info.id }).catch(() => {});
  });
  return () => void off.then((f) => f());
}

/** Reads the session's conversation once, when a panel shows it. */
export function ensureHistory(id: string) {
  if (state.conversations[id] || loading.has(id)) return;
  loading.add(id);
  void invoke<Entry[]>("session_history", { id, before: null, limit: HISTORY_PAGE }).then(
    (lines) => set(historyLoaded(state, id, lines)),
    () => set(historyLoaded(state, id, [])),
  ).finally(() => loading.delete(id));
}

/** Scrolled to the top: the page before what is shown. */
export async function loadOlder(id: string): Promise<void> {
  const c = state.conversations[id];
  if (!c?.older || c.firstSeq === null || loading.has(id)) return;
  loading.add(id);
  try {
    const lines = await invoke<Entry[]>("session_history", { id, before: c.firstSeq, limit: HISTORY_PAGE });
    const now = state.conversations[id];
    if (now) set({ ...state, conversations: { ...state.conversations, [id]: prependHistory(now, lines, HISTORY_PAGE) } });
  } finally {
    loading.delete(id);
  }
}

const subscribe = (l: () => void) => { watchers.add(l); return () => void watchers.delete(l); };
const notify = () => { for (const w of watchers) w(); };

export const useAgents = (): AgentsState => useSyncExternalStore(subscribe, () => state);
export const useAgentSpecs = (): AgentSpec[] => useSyncExternalStore(subscribe, () => specs);

/** The session this window's panel shows (`null`: its latest). */
let selected: string | null = null;
export function selectSession(id: string | null) {
  selected = id;
  notify();
}
export const useSelectedSession = (): string | null => useSyncExternalStore(subscribe, () => selected);

/** What « Demander à l’agent », a quote or a drop adds to the composer: chips, and text to put in the field. */
export interface ComposeRequest { chips: Chip[]; text: string; n: number }
let compose: ComposeRequest | null = null;
export function requestCompose(chips: Chip[], text = "") {
  compose = { chips, text, n: (compose?.n ?? 0) + 1 };
  notify();
}
export const useComposeRequest = (): ComposeRequest | null => useSyncExternalStore(subscribe, () => compose);
/** The request not taken yet (made before the composer mounted, e.g. the panel was closed), taken once. */
export function takeCompose(): ComposeRequest | null {
  const r = compose;
  compose = null;
  return r;
}

export const agentsState = () => state;

/** The session the conversation shows: the chosen one, else the project's latest open one. */
export function shownSession(): SessionInfo | undefined {
  const open = openSessions(state);
  return open.find((x) => x.id === selected) ?? open[open.length - 1];
}

/** The session whose turn `Ctrl+F2` (« Arrêter », `stopTask`) stops: the one shown by the agent panel holding
 * `target` (the focus), while it works (preflight F22). */
export function agentTurnAt(target: Element | null): string | null {
  const id = target?.closest?.("[data-agent-session]")?.getAttribute("data-agent-session");
  const s = id ? state.sessions.find((x) => x.id === id) : undefined;
  return s && ["starting", "running", "permission"].includes(s.state.state) ? s.id : null;
}
export const agentSpecs = () => specs;
export const agentName = (id: string) => specs.find((s) => s.id === id)?.name ?? id;
export const agentBadge = (id: string) => specs.find((s) => s.id === id)?.badge || agentName(id).slice(0, 2).toUpperCase();
export const conversationOf = (id: string): Conversation => state.conversations[id] ?? EMPTY;
