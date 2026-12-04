import { useSyncExternalStore } from "react";
import { core, onCore, type ProjectProfile, type RunConfig, type TaskState } from "../lib/core";
import { refreshDebug } from "../debug/session";
import type { RunChoice } from "./runConfigs";

// The window's view of its project's profile and tasks (conception phase 3 §6): the core detects and runs, this
// store mirrors (`project_profile` when the window opens and at each `projectProfile`, then the `taskState` events).

export interface ProjectView {
  profile: ProjectProfile | null;
  runs: RunConfig[];
  runError: string | null;
  tasks: TaskState[];
  /** The run island's selection (kept per project in this browser profile). */
  chosen: RunChoice | null;
}

let view: ProjectView = { profile: null, runs: [], runError: null, tasks: [], chosen: null };
const listeners = new Set<() => void>();
let storageKey = "";

function set(patch: Partial<ProjectView>) {
  view = { ...view, ...patch };
  listeners.forEach((l) => l());
}

export const projectView = (): ProjectView => view;
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};
export const useProject = (): ProjectView => useSyncExternalStore(subscribe, projectView);

export function chooseRun(choice: RunChoice) {
  set({ chosen: choice });
  if (storageKey) localStorage.setItem(storageKey, JSON.stringify(choice));
}

function setTask(t: TaskState) {
  set({ tasks: [...view.tasks.filter((x) => x.task !== t.task), t] });
}

/** The task's state, if it ran in this project since it opened. */
export const taskOf = (id: string, v: ProjectView = view) => v.tasks.find((t) => t.task === id);

async function load(windowLabel: string) {
  const st = await core.projectProfile(windowLabel);
  set({ profile: st.profile ?? view.profile, runs: st.runs, runError: st.runError, tasks: st.tasks });
}

export function bindProject(windowLabel: string, workspace: number, root: string): () => void {
  storageKey = `absinthe.run.${root}`;
  let saved: RunChoice | null = null;
  try { saved = JSON.parse(localStorage.getItem(storageKey) ?? "null") as RunChoice | null; } catch { /* a bad entry: none */ }
  // A window that switches project shows nothing of the previous one while the new one loads.
  set({ profile: null, runs: [], runError: null, tasks: [], chosen: saved });
  const off = onCore(windowLabel, (e) => {
    if (e.type === "projectProfile" && e.workspace === workspace) {
      set({ profile: e.profile });
      // `.absinthe/run.toml` or `launch.toml` may have changed with it.
      void load(windowLabel).catch(() => {});
      void refreshDebug(windowLabel).catch(() => {});
    } else if (e.type === "taskState" && e.workspace === workspace) {
      setTask({ task: e.task, term: e.term, running: e.running, url: e.url });
    }
  });
  void off.then(() => load(windowLabel)).catch(() => {});
  return () => void off.then((f) => f());
}
