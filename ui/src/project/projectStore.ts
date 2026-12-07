import { useSyncExternalStore } from "react";
import { core, onCore, type ProjectProfile, type RunConfig, type TaskState, type TrustInfo } from "../lib/core";
import { refreshDebug } from "../debug/session";
import type { RunChoice } from "./runConfigs";
import { tr } from "../lib/i18n.ts";

// The window's view of its project's profile and tasks (conception phase 3 §6): the core detects and runs, this
// store mirrors (`project_profile` when the window opens and at each `projectProfile`, then the `taskState` events).

export interface ProjectView {
  profile: ProjectProfile | null;
  runs: RunConfig[];
  runError: string | null;
  tasks: TaskState[];
  /** The run island's selection (kept per project in this browser profile). */
  chosen: RunChoice | null;
  /** Whether the project is trusted (conception phase 3 §12); `null` until the core answered. */
  trust: TrustInfo | null;
  /** « Rester en mode restreint »: the banner is closed in this window (the status bar keeps the badge). */
  trustDismissed: boolean;
}

let view: ProjectView = { profile: null, runs: [], runError: null, tasks: [], chosen: null, trust: null, trustDismissed: false };

/** Why a run control is disabled in restricted mode, and what a refused run says (`absinthe_core::trust::RESTRICTED`). */
export const RESTRICTED = tr("projectStore.trust_the_project_to_run");
/** Restricted mode: the project is known not to be trusted (not while the core is asked). */
export const restricted = (v: ProjectView = view) => v.trust?.trusted === false;
export const useRestricted = () => restricted(useProject());
/** A menu entry's label when restricted mode disables it (menus have no tooltip to say why). */
export const blockedLabel = (label: string, blocked: boolean) => (blocked ? tr("projectStore.restricted_label", { label }) : label);
export const dismissTrust = () => set({ trustDismissed: true });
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

async function loadTrust(windowLabel: string) {
  set({ trust: await core.projectTrustGet(windowLabel) });
}

async function load(windowLabel: string) {
  const st = await core.projectProfile(windowLabel);
  set({ profile: st.profile ?? view.profile, runs: st.runs, runError: st.runError, tasks: st.tasks });
}

export function bindProject(windowLabel: string, workspace: number, root: string): () => void {
  storageKey = `absinthe.run.${root}`;
  let saved: RunChoice | null = null;
  try { saved = JSON.parse(localStorage.getItem(storageKey) ?? "null") as RunChoice | null; } catch { /* a bad entry: none */ }
  // A window that switches project shows nothing of the previous one while the new one loads.
  set({ profile: null, runs: [], runError: null, tasks: [], chosen: saved, trust: null, trustDismissed: false });
  const off = onCore(windowLabel, (e) => {
    if (e.type === "projectProfile" && e.workspace === workspace) {
      set({ profile: e.profile });
      // `.absinthe/run.toml` or `launch.toml` may have changed with it.
      void load(windowLabel).catch(() => {});
      void refreshDebug(windowLabel).catch(() => {});
    } else if (e.type === "taskState" && e.workspace === workspace) {
      setTask({ task: e.task, term: e.term, running: e.running, url: e.url });
    } else if (e.type === "trustChanged") {
      void loadTrust(windowLabel).catch(() => {});
    }
  });
  void off.then(() => Promise.all([load(windowLabel), loadTrust(windowLabel)])).catch(() => {});
  return () => void off.then((f) => f());
}
