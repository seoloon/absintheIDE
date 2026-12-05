// The window's view of its project's Git repository: the core's latest status (`gitStatus` events), the writes under
// way (`gitOp`) and the last one that failed (the banner). One project per window: one store per window.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type GitChange = "none" | "added" | "modified" | "deleted" | "renamed" | "copied" | "typeChanged" | "untracked";
export type ConflictKind = "bothDeleted" | "addedByUs" | "deletedByThem" | "addedByThem" | "deletedByUs" | "bothAdded" | "bothModified";
/** `path`: relative to the repository root, `/`-separated. */
export interface GitEntry { path: string; origPath: string | null; index: GitChange; worktree: GitChange; conflict: ConflictKind | null; submodule: boolean }
export type RepoState =
  | { kind: "clean" } | { kind: "merging" } | { kind: "rebasing"; step: number; total: number }
  | { kind: "cherryPicking" } | { kind: "reverting" } | { kind: "bisecting" };
/** `branch`: `null` on a detached HEAD. */
export interface GitStatus {
  branch: string | null; oid: string | null; upstream: string | null; ahead: number; behind: number;
  state: RepoState; entries: GitEntry[]; stashCount: number; truncated: boolean;
  /** Paths Git ignores, relative to the root; an ignored folder ends with `/` and stands for all it holds. */
  ignored: string[];
}
/** Why a write failed (`absinthe_git::GitError`): the banner switches on `kind`. */
export type GitError =
  | { kind: "notARepo" } | { kind: "missing" } | { kind: "locked"; output: string }
  | { kind: "authRequired"; command: string; output: string } | { kind: "rejected"; reason: string }
  | { kind: "conflict"; output: string } | { kind: "diverged" } | { kind: "noUpstream" }
  | { kind: "failed"; command: string; stderr: string; code: number } | { kind: "cancelled" };
/** A write (`absinthe_git::GitOp`). */
export type GitOp =
  | { kind: "stage"; paths: string[] } | { kind: "unstage"; paths: string[] } | { kind: "stageAll" } | { kind: "unstageAll" }
  | { kind: "discard"; paths: string[] }
  | { kind: "commit"; message: string; amend: boolean; signOff: boolean }
  | { kind: "checkout"; target: string; create: string | null }
  | { kind: "createBranch"; name: string; from: string | null }
  | { kind: "renameBranch"; from: string; to: string }
  | { kind: "deleteBranch"; name: string; force: boolean }
  | { kind: "deleteRemoteBranch"; remote: string; name: string }
  | { kind: "merge"; from: string } | { kind: "rebase"; onto: string }
  | { kind: "cherryPick"; oid: string } | { kind: "revert"; oid: string } | { kind: "reset"; to: string; mode: "soft" | "mixed" | "hard" }
  | { kind: "continue" } | { kind: "abort" } | { kind: "skip" }
  | { kind: "fetch"; remote: string | null; prune: boolean }
  | { kind: "pull"; remote: string | null; strategy: "merge" | "rebase" | null }
  | { kind: "push"; remote: string | null; setUpstream: boolean; forceWithLease: boolean }
  | { kind: "addRemote"; name: string; url: string } | { kind: "removeRemote"; name: string }
  | { kind: "renameRemote"; from: string; to: string } | { kind: "setRemoteUrl"; name: string; url: string }
  | { kind: "stashPush"; message: string | null; includeUntracked: boolean; paths: string[] }
  | { kind: "stashApply"; index: number; pop: boolean } | { kind: "stashDrop"; index: number }
  | { kind: "worktreeAdd"; path: string; branch: string; create: boolean } | { kind: "worktreeRemove"; path: string; force: boolean }
  /** A block staged: the index's new content (bytes), written like `git add` would. */
  | { kind: "stageContent"; path: string; content: number[] }
  | { kind: "takeSide"; paths: string[]; side: "ours" | "theirs" } | { kind: "markResolved"; paths: string[] };
export type GitMissing = { kind: "notFound" } | { kind: "tooOld"; program: string; version: [number, number, number] };
/** `git_status`: the latest status (`null`: no repository), why git cannot run, the repository root, and the exact
 * command « Installer Git sur le système » types. */
export interface GitInfo {
  /** `false` while the core still looks for git and the repository. */
  ready: boolean;
  status: GitStatus | null; missing: GitMissing | null; root: string | null;
  /** Why git refused the repository (« dubious ownership »…). */
  error: string | null;
  systemInstall: string;
  /** Writes under way (« Annuler »). */
  running: number[];
  /** Restricted mode: Git is off for the project (no git runs in it). */
  restricted: boolean;
}

export interface Groups { conflicts: GitEntry[]; staged: GitEntry[]; unstaged: GitEntry[]; untracked: GitEntry[] }

/** The panel's lists, each sorted by path: a file staged then changed again is in « Indexés » and « Modifiés »; a
 * conflicted file only in « Conflits ». */
export function groups(entries: GitEntry[]): Groups {
  const g: Groups = { conflicts: [], staged: [], unstaged: [], untracked: [] };
  for (const e of [...entries].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))) {
    if (e.conflict) g.conflicts.push(e);
    else if (e.worktree === "untracked") g.untracked.push(e);
    else {
      if (e.index !== "none") g.staged.push(e);
      if (e.worktree !== "none") g.unstaged.push(e);
    }
  }
  return g;
}

const LETTERS: Record<GitChange, string> = { none: "", added: "A", modified: "M", deleted: "D", renamed: "R", copied: "C", typeChanged: "T", untracked: "U" };
export const changeLetter = (c: GitChange): string => LETTERS[c];
/** The colour token of a change (jet-01: added accent, modified warning, deleted danger). */
export const changeColor = (c: GitChange | "conflict"): string =>
  c === "added" || c === "untracked" ? "var(--color-accent)" : c === "deleted" || c === "conflict" ? "var(--color-danger)" : "var(--color-accent-2)";
/** Whether Git ignores `path` (absolute, in the repository at `root`): it is in `ignored` or inside an ignored folder. */
export function ignoredBy(path: string, root: string, ignored: Set<string>): boolean {
  const base = /[\\/]$/.test(root) ? root : root + (root.includes("\\") ? "\\" : "/");
  if (!path.startsWith(base)) return false;
  const rel = path.slice(base.length).replace(/\\/g, "/");
  if (ignored.has(rel) || ignored.has(rel + "/")) return true;
  for (let i = rel.indexOf("/"); i >= 0; i = rel.indexOf("/", i + 1)) if (ignored.has(rel.slice(0, i + 1))) return true;
  return false;
}
/** `crates/core/src/lib.rs` → [`lib.rs`, `crates/core/src`]. */
export function splitPath(path: string): [string, string] {
  const i = path.lastIndexOf("/");
  return i < 0 ? [path, ""] : [path.slice(i + 1), path.slice(0, i)];
}

// ---- The window's store ----

export interface GitView {
  /** `undefined`: not known yet. */
  info: GitInfo | undefined;
  running: number;
  /** Writes ended since the window opened (lists that a write may change read again). */
  done: number;
  /** The last write that failed (the banner), until dismissed or another write starts. */
  failure: { id: number; error: GitError } | null;
  /** Pushes of this window that succeeded (the pull request card reads again). */
  pushed: number;
  /** « Historique du fichier »: the file whose history « Historique » shows (from the repository root); `null`: all. */
  historyPath: string | null;
}

const EMPTY: GitView = { info: undefined, running: 0, done: 0, failure: null, pushed: 0, historyPath: null };
let view: GitView = EMPTY;
const watchers = new Set<() => void>();
const running = new Set<number>();
/** Writes of this window, by id (the banner retries them). */
const ops = new Map<number, GitOp>();
/** How each write ended, for `waitOp` (an op may end before `git_op` returns its id). */
const ended = new Map<number, GitError | null>();
const waiting = new Map<number, (e: GitError | null) => void>();
let window_ = "";

function set(next: Partial<GitView>) {
  view = { ...view, ...next };
  watchers.forEach((w) => w());
}

const refetch = () => invoke<GitInfo>("git_status", { window: window_ }).then((info) => {
  info.running.forEach((id) => running.add(id));
  set({ info, running: running.size });
}, () => {});

type GitEvent =
  | { type: "gitStatus"; workspace: number; status: GitStatus | null }
  | { type: "gitOp"; workspace: number; id: number; state: { kind: "running" } | { kind: "done" } | { kind: "failed"; error: GitError } }
  | { type: string; workspace?: number };

/** Follows the project's Git state in this window (from `Workbench`); returns the unbinding. */
export function bindGit(windowLabel: string, workspace: number): () => void {
  window_ = windowLabel;
  // Another project (or the same, again): nothing of the previous one stays.
  running.clear(); ops.clear(); ended.clear(); waiting.clear();
  view = EMPTY;
  const off = listen<GitEvent>("core", ({ payload: e }) => {
    if (e.workspace !== workspace) return;
    if (e.type === "gitStatus" && "status" in e) {
      // No repository, or no git (or no longer: git found again): the reason and the root come with `git_status`.
      if (e.status === null || !view.info?.ready || !view.info.root || view.info.missing) void refetch();
      else set({ info: { ...view.info, status: e.status } });
    } else if (e.type === "gitOp" && "state" in e) {
      if (e.state.kind === "running") {
        running.add(e.id);
        set({ running: running.size, failure: null });
        return;
      }
      running.delete(e.id);
      const error = e.state.kind === "failed" ? e.state.error : null;
      const waiter = waiting.get(e.id);
      if (waiter) { waiter(error); waiting.delete(e.id); } else ended.set(e.id, error);
      // Kept for a `waitOp` that has not asked yet; never more than a few.
      if (ended.size > 50) ended.delete(ended.keys().next().value!);
      // Cancelled by the user: nothing to tell.
      const pushed = !error && ops.get(e.id)?.kind === "push" ? view.pushed + 1 : view.pushed;
      set({ running: running.size, done: view.done + 1, pushed, failure: error && error.kind !== "cancelled" ? { id: e.id, error } : view.failure });
    }
  }, { target: windowLabel });
  void off.then(refetch);
  return () => void off.then((f) => f());
}

export function useGit(): GitView {
  return useSyncExternalStore((l) => { watchers.add(l); return () => void watchers.delete(l); }, () => view);
}

/** Starts `op` in the core (it outlives the window); its id. */
export async function startOp(op: GitOp): Promise<number> {
  const id = await invoke<number>("git_op", { window: window_, op });
  ops.set(id, op);
  // It may have failed already: the banner renders again with its op (its action needs it).
  if (view.failure?.id === id) set({});
  return id;
}

/** How write `id` ended: `null` when it succeeded. */
export function waitOp(id: number): Promise<GitError | null> {
  if (ended.has(id)) {
    const error = ended.get(id)!;
    ended.delete(id);
    return Promise.resolve(error);
  }
  return new Promise((resolve) => waiting.set(id, resolve));
}

/** « Annuler »: every write under way in the project (git killed; each fails as cancelled). */
export const cancelRunning = () => Promise.all([...running].map((id) => invoke<boolean>("git_cancel", { window: window_, id })));

/** The write of this window that has `id`, if it was this window's. */
export const opOf = (id: number): GitOp | undefined => ops.get(id);
export const dismissFailure = () => set({ failure: null });
/** « Historique du fichier » (`path` from the repository root), or the whole history (`null`). */
export const setHistoryPath = (path: string | null) => set({ historyPath: path });
/** « Actualiser »: the status is read again (its event follows). */
export const refreshGit = () => void refetch();
/** « Sortie › Git »: the Output panel's entry for the project's Git output. */
export const GIT_OUTPUT = "Git";
