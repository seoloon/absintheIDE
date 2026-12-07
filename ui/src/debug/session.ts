import { useSyncExternalStore } from "react";
import { core, onCore, type Breakpoint, type StartOutcome, type DapStopped, type DebugOutput, type LaunchConfig, type SessionInfo } from "../lib/core";
import { tr } from "../lib/i18n.ts";

// The window's view of the project's debugging (conception §9): sessions belong to the core and outlive the window;
// this store only mirrors them (`debug_state` when the window opens, then the `debug*` events) and asks the core.

/** A DAP stack frame. */
export interface Frame { id: number; name: string; line: number; column: number; source?: { name?: string; path?: string; sourceReference?: number }; presentationHint?: string }
/** Where the editors highlight the current line; `seq` grows at each stop or frame chosen (the editor scrolls there). */
export interface Location { path: string; line: number; seq: number }

export interface DebugView {
  configs: LaunchConfig[];
  configError: string | null;
  /** `.absinthe/launch.toml` exists. */
  file: boolean;
  /** The toolbar's configuration. */
  chosen: string | null;
  /** The project's running sessions, oldest first (a js-debug program is the child of its launcher). */
  sessions: SessionInfo[];
  /** The stopped session the panels show. */
  active: number | null;
  thread: number | null;
  frames: Frame[];
  frame: Frame | null;
  location: Location | null;
  breakpoints: ReadonlyMap<string, Breakpoint[]>;
  console: DebugOutput[];
  /** A step before debugging (« Compilation… »). */
  busy: string | null;
}

let view: DebugView = {
  configs: [], configError: null, file: false, chosen: null, sessions: [], active: null, thread: null, frames: [], frame: null,
  location: null, breakpoints: new Map(), console: [], busy: null,
};
const listeners = new Set<() => void>();
let seq = 0;

function set(patch: Partial<DebugView>) {
  view = { ...view, ...patch };
  listeners.forEach((l) => l());
}

export const debugView = (): DebugView => view;
export function subscribeDebug(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
export const useDebug = (): DebugView => useSyncExternalStore(subscribeDebug, debugView);

/** Windows paths are case-insensitive and adapters write them their own way (`d:\…`, `D:/…`). */
export const samePath = (a: string, b: string) => {
  const norm = (p: string) => (/^[a-zA-Z]:/.test(p) ? p.replace(/\//g, "\\").toLowerCase() : p);
  return norm(a) === norm(b);
};

/** A session's root (what « Arrêter » stops: its children go with it). */
export function rootOf(id: number): number {
  let s = view.sessions.find((x) => x.id === id);
  while (s?.parent != null) {
    const parent = view.sessions.find((x) => x.id === s!.parent);
    if (!parent) break;
    s = parent;
  }
  return s?.id ?? id;
}

/** The session the toolbar drives: the stopped one, else the newest. */
export const current = (v: DebugView = view): SessionInfo | undefined =>
  v.sessions.find((s) => s.id === v.active) ?? v.sessions[v.sessions.length - 1];

/** How the gutter shows the breakpoint at `line` of `path`: no session has it yet, the adapter took it, or not. */
export function verification(v: DebugView, path: string, line: number): { state: "idle" | "verified" | "unverified"; message?: string } {
  const lists = v.sessions.flatMap((s) => Object.entries(s.breakpoints).filter(([p]) => samePath(p, path)).map(([, l]) => l));
  if (!lists.length) return { state: "idle" };
  // The core tags each answer with the line it was asked for (the adapter may move it, or omit `line`).
  const mine = lists.flat().filter((b) => (b.requested ?? b.line) === line);
  const taken = mine.find((b) => b.verified);
  if (taken) return { state: "verified", message: taken.line && taken.line !== line ? tr("session.moved_to_line", { line: taken.line }) : undefined };
  return { state: "unverified", message: mine.find((b) => b.message)?.message };
}

const CAP = 256 * 1024;
function pushConsole(items: DebugOutput[]) {
  let out = [...view.console, ...items];
  let size = out.reduce((n, o) => n + o.output.length, 0);
  while (size > CAP && out.length > 1) size -= out.shift()!.output.length;
  set({ console: out });
}

/** Sessions this window started (kept across a reload): it opens their files when they stop. */
const STARTED = "absinthe.debug.started";
const startedHere = (id: number) => (JSON.parse(sessionStorage.getItem(STARTED) ?? "[]") as number[]).includes(id);
export function markStarted(id: number) {
  sessionStorage.setItem(STARTED, JSON.stringify([...(JSON.parse(sessionStorage.getItem(STARTED) ?? "[]") as number[]).slice(-20), id]));
}

interface Hooks { root: string; openAt: (path: string, line: number) => void; fail: (e: unknown) => void }
let hooks: Hooks | null = null;

/** A frame's file, written like the project's documents when it is in the project (one document per file). */
function projectPath(path: string): string {
  const root = hooks?.root ?? "";
  return root && path.toLowerCase().startsWith(root.toLowerCase()) ? root + path.slice(root.length) : path;
}

/** Shows `frame`: the editors highlight its line, its variables are read. `reveal`: open its file here. */
export function selectFrame(frame: Frame, reveal = true) {
  const path = frame.source?.path;
  set({ frame, location: path ? { path: projectPath(path), line: frame.line, seq: ++seq } : null });
  if (path && reveal) hooks?.openAt(projectPath(path), frame.line);
}

async function loadStack(session: number, body: DapStopped | null, reveal: boolean) {
  let thread = body?.threadId ?? null;
  try {
    if (thread == null) thread = (await core.debugRequest<{ threads: { id: number }[] }>(session, "threads", {})).threads[0]?.id ?? null;
    if (thread == null) return;
    const { stackFrames } = await core.debugRequest<{ stackFrames: Frame[] }>(session, "stackTrace", { threadId: thread, startFrame: 0, levels: 100 });
    if (view.active !== session) return;
    set({ thread, frames: stackFrames });
    // The first frame with a file: Node's internals (`sourceReference` only) are above the user's code at times.
    const top = stackFrames.find((f) => f.source?.path && f.presentationHint !== "label") ?? stackFrames[0];
    if (top) selectFrame(top, reveal);
  } catch (e) {
    pushConsole([{ category: "stderr", output: `${String(e)}\n` }]);
  }
}

function patchSession(id: number, patch: Partial<SessionInfo>) {
  set({ sessions: view.sessions.map((s) => (s.id === id ? { ...s, ...patch } : s)) });
}

/** Reads the project's configurations again (after `.absinthe/launch.toml` changed). */
export async function refreshDebug(windowLabel: string) {
  const st = await core.debugState(windowLabel);
  const chosen = view.chosen && st.configurations.some((c) => c.name === view.chosen) ? view.chosen : st.configurations[0]?.name ?? null;
  set({ configs: st.configurations, configError: st.error, file: st.file, chosen });
  return st;
}

/** Mirrors the core's debugging for this window: the state now, then the events. */
export function bindDebug(windowLabel: string, workspace: number, h: Hooks): () => void {
  hooks = h;
  let alive = true;
  const off = onCore(windowLabel, (e) => {
    if (!e.type.startsWith("debug") || !("workspace" in e) || e.workspace !== workspace) return;
    switch (e.type) {
      case "debugStarted":
        set({ sessions: [...view.sessions, { id: e.session, parent: e.parent, workspace, name: e.name, stopped: null, output: "", breakpoints: {} }] });
        break;
      case "debugStopped": {
        patchSession(e.session, { stopped: e.body });
        set({ active: e.session, frames: [], frame: null });
        void loadStack(e.session, e.body, document.hasFocus() || startedHere(rootOf(e.session)));
        break;
      }
      case "debugContinued":
        patchSession(e.session, { stopped: null });
        if (view.active === e.session) set({ active: null, thread: null, frames: [], frame: null, location: null });
        break;
      case "debugOutput":
        pushConsole(e.items);
        break;
      case "debugVerified": {
        const s = view.sessions.find((x) => x.id === e.session);
        if (s) patchSession(e.session, { breakpoints: { ...s.breakpoints, [e.path]: e.breakpoints } });
        break;
      }
      case "debugBreakpoints": {
        const map = new Map(view.breakpoints);
        if (e.breakpoints.length) map.set(e.path, e.breakpoints);
        else map.delete(e.path);
        set({ breakpoints: map });
        break;
      }
      case "debugTerminated": {
        const ended = view.active === e.session ? { active: null, thread: null, frames: [], frame: null, location: null } : {};
        set({ sessions: view.sessions.filter((s) => s.id !== e.session), ...ended });
        if (e.error) {
          pushConsole([{ category: "stderr", output: `${e.error}\n` }]);
          if (startedHere(e.session)) hooks?.fail(e.error);
        }
        break;
      }
    }
  });
  void off.then(() => refreshDebug(windowLabel)).then((st) => {
    if (!alive) return;
    set({
      sessions: st.sessions,
      breakpoints: new Map(Object.entries(st.breakpoints.files)),
      console: st.sessions.filter((s) => s.output).map((s) => ({ category: "stdout", output: s.output })),
    });
    // A session stopped before this window opened (or reloaded): shown where it is, without opening files.
    const stopped = [...st.sessions].reverse().find((s) => s.stopped);
    if (stopped) {
      set({ active: stopped.id });
      void loadStack(stopped.id, stopped.stopped, false);
    }
  }, () => {});
  return () => { alive = false; hooks = null; void off.then((f) => f()); };
}

export const chooseConfig = (name: string) => set({ chosen: name });
export const setBusy = (busy: string | null) => set({ busy });
export const clearConsole = () => set({ console: [] });

/** Starts configuration `name` (`noDebug`: « Lancer »); the console starts afresh. Not allowed yet in this project:
 * the outcome says what it runs (the caller asks, then `debugApprove`). */
export async function startConfig(windowLabel: string, name: string, noDebug: boolean): Promise<StartOutcome> {
  set({ chosen: name });
  const r = await core.debugStart(windowLabel, name, noDebug);
  if (r.kind === "started") {
    set({ console: [] });
    markStarted(r.session);
  }
  return r;
}

/** « Pause » (`F6`): the running program stops where it is (the first thread for adapters that want one). */
export async function pause() {
  const s = current();
  if (!s || view.active != null) return;
  const { threads } = await core.debugRequest<{ threads: { id: number }[] }>(s.id, "threads", {});
  await core.debugRequest(s.id, "pause", { threadId: threads[0]?.id ?? 0 });
}

/** « Continuer », « Pas à pas »…: the stopped session's thread. */
export async function step(command: "continue" | "next" | "stepIn" | "stepOut") {
  const s = view.active;
  if (s == null || view.thread == null) return;
  await core.debugRequest(s, command, { threadId: view.thread });
}

/** « Arrêter »: the current session and the sessions around it (js-debug's launcher and program). */
export function stopCurrent() {
  const s = current();
  if (s) void core.debugStop(rootOf(s.id));
}

/** The console's line: evaluated in the chosen frame (or globally while running). */
export async function evaluate(expression: string) {
  const s = view.active ?? current()?.id;
  if (s == null) return;
  pushConsole([{ category: "input", output: `› ${expression}\n` }]);
  try {
    const r = await core.debugRequest<{ result: string }>(s, "evaluate", { expression, context: "repl", ...(view.frame ? { frameId: view.frame.id } : {}) });
    pushConsole([{ category: "result", output: `${r.result}\n` }]);
  } catch (e) {
    pushConsole([{ category: "stderr", output: `${String(e)}\n` }]);
  }
}
