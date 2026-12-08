// Typed access to the Rust core: commands and the single "core" event.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { DropTarget, PanelInfo, PanelKind } from "../dock/types";
import type { LspDiagnostic } from "../lsp/diagnostics";
import { isMac } from "../workbench/keymap";
import type { GitError, GitInfo, GitOp, GitStatus } from "../git/gitStore";
import type { DiffSide } from "../git/diffSides";
import type { DepsView } from "../deps/depsStore";
import type { AgentEvent, AgentSpec, FileSummary } from "../agents/agentsStore";
import type { ContentBlock } from "../agents/conversation";
import type { LocalEdit } from "../lsp/applyEdit";
import { tr } from "./i18n.ts";

export interface WorkspaceInfo { id: number; name: string; root: string }
export interface WindowInfo { label: string; workspace: WorkspaceInfo | null; dock: unknown | null }
export interface RecentProject { path: string; name: string; openedAt: number; folder: string | null }
/** The home list's extras: the stack (« Rust · Tauri ») and how many windows have the project open. */
export interface HomeOverview { path: string; stack: string[]; windows: number }
export interface HomeFound { profile: ProjectProfile; ms: number; dockerRunning: boolean | null }
export interface DirEntry { name: string; isDir: boolean; isSymlink: boolean }
export interface CloseCheck { dirty: string[]; running: string[] }
/** Private memory in MB: total, and by group (« IDE », « Interface », each server…), largest first. */
export interface AppMemory { total: number; parts: [string, number][] }

export type CoreEvent =
  | { type: "panelAdded"; panel: PanelInfo; drop: DropTarget | null }
  | { type: "panelRemoved"; id: string }
  | { type: "docChanged"; doc: number; version: number }
  | { type: "docStatus"; doc: number; dirty: boolean; conflict: boolean }
  | { type: "fsChanged"; workspace: number; paths: string[] }
  | { type: "confirmClose"; workspace: number | null; dirty: string[]; running: string[] }
  | { type: "lspMessage"; server: string; message: unknown }
  | { type: "diagnostics"; server: string; uri: string; diagnostics: LspDiagnostic[] }
  | { type: "lspStatus"; server: string; state: LspState }
  | { type: "lspLog"; server: string; text: string }
  | { type: "cargoOutput"; workspace: number; text: string }
  | { type: "cargoRun"; workspace: number; run: CargoRun }
  | { type: "debugStarted"; workspace: number; session: number; parent: number | null; name: string }
  | { type: "debugStopped"; workspace: number; session: number; body: DapStopped }
  | { type: "debugContinued"; workspace: number; session: number; body: unknown }
  | { type: "debugOutput"; workspace: number; session: number; items: DebugOutput[] }
  | { type: "debugTerminated"; workspace: number; session: number; error: string | null }
  | { type: "debugVerified"; workspace: number; session: number; path: string; breakpoints: DapBreakpoint[] }
  | { type: "debugBreakpoints"; workspace: number; path: string; breakpoints: Breakpoint[] }
  | { type: "gitStatus"; workspace: number; status: GitStatus | null }
  | { type: "gitOp"; workspace: number; id: number; state: { kind: "running" } | { kind: "done" } | { kind: "failed"; error: GitError } }
  | { type: "gitLog"; workspace: number; text: string }
  | { type: "agentLog"; text: string }
  | AgentEvent
  | { type: "projectProfile"; workspace: number; profile: ProjectProfile }
  | { type: "taskState"; workspace: number; task: string; term: number; running: boolean; url: string | null }
  | { type: "depsUpdated"; workspace: number; deps: DepsView }
  /** The Docker engine's state and snapshot changed (`DockerView`). */
  | { type: "dbChanged" }
  | { type: "dbProvision"; step: string }
  | { type: "cloneProgress"; id: string; line: string }
  | { type: "sshPrompt"; id: string; alias: string; prompt: unknown }
  | { type: "sshStatus"; alias: string; state: string; message: string | null }
  | { type: "environmentChanged"; workspace: number; name: string }
  | { type: "dbQuery"; console: string; update: unknown }
  | { type: "dockerView"; view: unknown }
  /** New lines of the followed container's log (`LogLine[]`); `next`: the sequence after them. */
  | { type: "dockerLogs"; container: string; lines: unknown; next: number }
  /** The trusted folders changed: each window asks again whether its project is (`projectTrustGet`). */
  | { type: "trustChanged"; trusted: string[] }
  /** A terminal's shell changed state (its integration's marks; `running` on the alternate screen too). */
  | { type: "terminalShell"; term: number; state: TermShellState };

export type TermShellState = "unknown" | "prompt" | "input" | "running";
/** One of the terminal's suggestions (`absinthe_project::complete::Suggestion`): `insert` replaces the word typed. */
export interface TermSuggestion {
  label: string; insert: string; detail: string | null;
  kind: "subcommand" | "option" | "argument" | "script" | "path" | "branch" | "history";
}

/** What the project is made of (`absinthe_project::ProjectProfile`); `dir` / `cwd` relative to the root (`""`: the root). */
export interface ProjectProfile {
  technologies: { id: string; label: string; version: string | null }[];
  packageManagers: { kind: "cargo" | "npm" | "pnpm" | "yarn" | "bun" | "uv" | "pip"; dir: string; lockfile: string | null }[];
  scripts: Script[];
  cargo: { members: string[]; targets: { package: string; name: string; kind: string }[] } | null;
  services: { name: string; image: string | null }[];
  recommendedTools: ToolHint[];
  warnings: string[];
}
/** A task found in the manifests (`id`: `npm:ui:test`, `tauri::dev`, `cargo:test:absinthe-core`…). */
export interface Script { id: string; label: string; command: string; cwd: string; source: "packageJson" | "cargo" | "tauri" | "uv" }
/** A tool the project needs; `install`: the command proposed when it is missing. */
export interface ToolHint { id: string; label: string; present: boolean; install: string | null }
/** A `.absinthe/run.toml` configuration; `debug`: the `launch.toml` configuration its insect starts. */
export interface RunConfig { name: string; command: string; cwd?: string | null; env?: Record<string, string>; debug?: string | null }
/** A task of the project: its terminal, whether it runs, the local address its output showed. */
export interface TaskState { task: string; term: number; running: boolean; url: string | null }
/** What a task runs (`cwd` absolute), shown before a `run.toml` configuration first runs. */
export interface TaskCommand { id: string; name: string; command: string; cwd: string; env: Record<string, string> }
export type TaskOutcome = { kind: "started"; panel: PanelInfo } | { kind: "approve"; hash: string; command: TaskCommand };
export interface ProjectState { profile: ProjectProfile | null; runs: RunConfig[]; runError: string | null; tasks: TaskState[] }
/** Whether the window's project is trusted (conception phase 3 §12); `covering`: the entries that make it so
 * (« Retirer la confiance » removes them); `parent`: the parent folder offered (none when too broad); `list`: every
 * trusted folder (« Réglages › Sécurité »). */
export interface TrustInfo { trusted: boolean; covering: string[]; parent: string | null; list: string[] }

/** A branch (`origin/main` for a remote one); `lastCommitTime`: Unix seconds. */
export interface GitBranch { name: string; remote: string | null; upstream: string | null; ahead: number; behind: number; head: boolean; lastCommitTime: number }
/** URLs without credentials; `web`: its page (`null` for a local remote). */
export interface GitRemote { name: string; fetchUrl: string; pushUrl: string; web: string | null }
export interface GitStash { index: number; message: string; oid: string }
export interface GitWorktree { path: string; branch: string | null; head: string | null; locked: boolean; prunable: boolean; current: boolean }
/** A file's content for the diff view (`text`: UTF-8 without NUL; `exists: false`: absent from that revision). */
export interface FileText { text: string | null; binary: boolean; size: number; exists: boolean }
/** A commit of the history (`time`: Unix seconds; `refs`: short names, `head` for what is checked out). */
export interface GitCommit { oid: string; parents: string[]; author: string; email: string; time: number; refs: { name: string; kind: "head" | "branch" | "remote" | "tag" }[]; subject: string }
/** A row of the history graph: the dot on `lane`; `edges` drawn from the previous row (`fromLane`) to this one (`toLane`). */
export interface GraphRow { lane: number; color: number; edges: { fromLane: number; toLane: number; kind: "straight" | "merge" | "branch"; color: number }[] }
export interface LogQuery { all: boolean; path: string | null; skip: number; limit: number }
export interface PullRequest { number: number; draft: boolean; state: "OPEN" | "CLOSED" | "MERGED" | string; url: string; checks: { passed: number; failed: number; pending: number } }
export type PrLookup = { kind: "found"; pr: PullRequest } | { kind: "noPullRequest" } | { kind: "loggedOut" } | { kind: "failed"; message: string };
/** `lookup: null`: gh is not installed. `web`: the remote's page, never with a credential. */
export interface PrInfo { lookup: PrLookup | null; web: string | null; base: string; install: string; login: string }
/** What a destructive write would lose (`git_loss`). */
export interface GitLoss { files: string[]; commits: number; description: string }

/** A project breakpoint (`line`: 1-based). */
export interface Breakpoint { line: number; condition?: string }
/** What an adapter made of a breakpoint (DAP `Breakpoint`). */
export interface DapBreakpoint { id?: number; verified: boolean; line?: number; message?: string; /** The line it answers for (core). */ requested?: number }
/** DAP `stopped` body. */
export interface DapStopped { reason: string; threadId?: number; description?: string; text?: string; allThreadsStopped?: boolean }
/** A piece of a session's console (`category`: `stdout`, `stderr`, `console`…). */
export interface DebugOutput { category?: string; output: string }
/** A `.absinthe/launch.toml` configuration: `type` `lldb`, `node` or `chrome`, then the adapter's own options. */
export interface LaunchConfig { name: string; type: string; request: "launch" | "attach"; [option: string]: unknown }
/** A running debugging session as the core keeps it. */
export interface SessionInfo {
  id: number; parent: number | null; workspace: number; name: string;
  stopped: DapStopped | null; output: string; breakpoints: Record<string, DapBreakpoint[]>;
}
export interface DebugState {
  configurations: LaunchConfig[]; error: string | null; file: boolean; sessions: SessionInfo[];
  breakpoints: { files: Record<string, Breakpoint[]> };
}
/** What a `.absinthe/launch.toml` configuration runs, shown before it first does (`env`: « NAME=value », in clear). */
export interface DebugCommand { kind: string; request: string; runtime: string[]; program: string[]; cwd: string | null; env: string[]; other: string[] }
/** `debug_start`: started, or not allowed in this project yet (or changed since): show `command`, then `debugApprove`. */
export type StartOutcome = { kind: "started"; session: number } | { kind: "approve"; hash: string; command: DebugCommand };
/** A configuration to add to `.absinthe/launch.toml`: `text` is exactly what gets written. */
export interface DebugProposal { config: LaunchConfig; text: string; creates: boolean; exists: boolean }
/** What « Déboguer » of a rust-analyzer runnable builds. */
export interface CargoTarget { name: string; args: string[]; executableArgs: string[]; cwd: string | null }

/** A project's `cargo build | check | clippy` (« Cargo »); `success`: `null` while it runs. A new `id` is a new run. */
export interface CargoRun { id: number; command: string; success: boolean | null; errors: number; warnings: number }

/** A language server's state (`busy`: working). `install`: the command proposed when it is missing. */
export type LspState =
  | { kind: "starting" }
  | { kind: "running"; busy: boolean }
  | { kind: "restarting"; attempt: number }
  | { kind: "failed"; message: string; install: string | null }
  | { kind: "stopped" }
  /** Not started: the project is not trusted and the server would run its code (ESLint, Tailwind). */
  | { kind: "restricted" };

/** A language-server or debug-adapter module of the IDE (« Réglages › Modules »); `size` in bytes. `missing`: not
 * shipped and not installed yet (codelldb). */
export interface LspModule {
  id: string;
  servers: string[];
  version: string | null;
  source: "user" | "updated" | "bundled" | "system" | "missing";
  size: number;
  /** In the installer; not (codelldb): pinned version only, and « Désinstaller » instead of « Revenir à la version livrée ». */
  shipped: boolean;
}

/** A page of a Next.js app (« Routes »): `/blog/[slug]` and its file (absolute). */
export interface NextRoute { url: string; file: string }
/** A Next.js app of the project: the folder of its `next.config.*`, and its pages by URL. */
export interface NextApp { dir: string; routes: NextRoute[] }

/** The entry that shows a file in the system's file manager (`core.revealPath`). */
export interface FileHit { path: string; score: number; positions: number[] }
export interface LspRange { start: { line: number; character: number }; end: { line: number; character: number } }
export interface WorkspaceSymbol { name: string; kind: number; container: string | null; path: string; range: LspRange; server: string }

/** A file the agent proposes (`proposals_file`): its three texts (`null`: absent there) and its blocks. */
export interface ProposalFile {
  proposal:
    | { kind: "text"; path: string; hunks: { id: string; baseRange: { start: number; end: number }; userRange: { start: number; end: number }; userText: string; agentText: string; conflict: boolean }[] }
    | { kind: "created"; path: string; bytes: number; lines: number; id: string }
    | { kind: "deleted"; path: string; id: string }
    | { kind: "renamed"; from: string; to: string; id: string }
    | { kind: "binary"; path: string; before: number | null; after: number | null; conflict: boolean; id: string }
    | null;
  base: string | null; agent: string | null; user: string | null;
}
/** `proposals_apply`: `local` to apply in this window (undoable), files not written, files not accepted and why. */
export interface ApplyOutcome { local: LocalEdit[]; unsaved: string[]; errors: string[]; accepted: number[] }
/** Errors of the session commands: `agentConfig` (show the files, approve, try again), `tooManyActive`. */
export type AgentsError =
  | { kind: "message"; message: string }
  | { kind: "agentConfig"; files: { path: string; keys: string[]; hooks: string[]; servers: string[]; hash: string }[] }
  | { kind: "tooManyActive"; max: number; ready: string[] };
export type PermissionAnswer = "allowOnce" | "alwaysForProject" | "reject";

export const revealLabel = isMac ? tr("core.reveal_in_finder") : tr("core.show_in_file_explorer");

export const onCore = (window: string, handler: (e: CoreEvent) => void): Promise<UnlistenFn> =>
  listen<CoreEvent>("core", (e) => handler(e.payload), { target: window });

export const core = {
  windowInfo: (window: string) => invoke<WindowInfo>("window_info", { window }),
  listPanels: (window: string) => invoke<PanelInfo[]>("list_panels", { window }),
  addPanel: (window: string, kind: PanelKind, drop?: DropTarget) => invoke<PanelInfo>("add_panel", { window, kind, drop: drop ?? null }),
  closePanel: (window: string, id: string) => invoke<void>("close_panel", { window, id }),
  movePanel: (id: string, from: string, to: string, drop: DropTarget | null) => invoke<void>("move_panel", { id, from, to, drop }),
  newWindow: (window: string, welcome = true) => invoke<string>("new_window", { window, welcome }),
  windowStatus: (window: string) => invoke<{ windowIndex: number; windowCount: number; monitorIndex: number | null; monitorCount: number }>("window_status", { window }),
  appMemory: () => invoke<AppMemory>("app_memory"),
  openHomeWindow: () => invoke<string>("open_home_window"),
  perfMode: () => invoke<boolean>("perf_mode"),
  siblingWindows: (window: string) => invoke<string[]>("sibling_windows", { window }),
  saveWindowDock: (window: string, dock: unknown) => invoke<void>("save_window_dock", { window, dock }),
  beginPanelDrag: (window: string, id: string) => invoke<void>("begin_panel_drag", { window, id }),
  dropPanelHere: (window: string, drop: DropTarget) => invoke<void>("drop_panel_here", { window, drop }),
  endPanelDragOutside: (window: string, id: string) => invoke<string | null>("end_panel_drag_outside", { window, id }),
  recentProjects: () => invoke<RecentProject[]>("recent_projects"),
  homeOverview: (paths: string[]) => invoke<HomeOverview[]>("home_overview", { paths }),
  homeDetect: (path: string) => invoke<HomeFound>("home_detect", { path }),
  sshStatus: () => invoke<SshHost[]>("ssh_status"),
  sshDisconnect: (alias: string) => invoke<void>("ssh_disconnect", { alias }),
  sshInspect: (alias: string) => invoke<SshInspect>("ssh_inspect", { alias }),
  sshForward: (alias: string, port: number, stop = false) => invoke<number>("ssh_forward", { alias, port, stop }),
  sshHosts: () => invoke<string[]>("ssh_hosts"),
  sshConnect: (window: string, alias: string) => invoke<void>("ssh_connect", { window, alias }),
  sshAnswer: (id: string, yes: boolean, secret?: string) => invoke<void>("ssh_answer", { id, yes, secret }),
  gitClone: (window: string, id: string, url: string, parent: string) => invoke<string>("git_clone", { window, id, url, parent }),
  gitCloneCancel: (id: string) => invoke<void>("git_clone_cancel", { id }),
  setRecentFolder: (paths: string[], folder: string | null) => invoke<void>("set_recent_folder", { paths, folder }),
  workspaceLosses: (workspace: number) => invoke<CloseCheck>("workspace_losses", { workspace }),
  forgetRecentProject: (path: string) => invoke<void>("forget_recent_project", { path }),
  openProject: (path: string, window: string | null, target: "thisWindow" | "newWindow") => invoke<string>("open_project", { path, window, target }),
  closeWorkspace: (workspace: number, force: boolean) => invoke<CloseCheck>("close_workspace", { workspace, force }),
  closeProject: (window: string, force: boolean) => invoke<CloseCheck>("close_project", { window, force }),
  listDir: (workspace: number, path: string) => invoke<DirEntry[]>("list_dir", { workspace, path }),
  nextRoutes: (window: string) => invoke<NextApp[]>("next_routes", { window }),
  createFile: (workspace: number, path: string) => invoke<void>("create_file", { workspace, path }),
  createDir: (workspace: number, path: string) => invoke<void>("create_dir", { workspace, path }),
  renamePath: (workspace: number, from: string, to: string) => invoke<void>("rename_path", { workspace, from, to }),
  deletePath: (workspace: number, path: string) => invoke<void>("delete_path", { workspace, path }),
  openFile: (window: string, path: string) => invoke<PanelInfo>("open_file", { window, path }),
  panelCloseRisk: (window: string, id: string) => invoke<"unsaved" | "running" | null>("panel_close_risk", { window, id }),
  /** `cwd`: a folder of the project (default: its root). */
  openTerminal: (window: string, cwd?: string) => invoke<PanelInfo>("open_terminal", { window, cwd: cwd ?? null }),
  /** « Réglages › Terminal »: the shells found on this machine, the default one first. */
  terminalShells: () => invoke<{ label: string; path: string }[]>("terminal_shells"),
  /** The terminal's suggestions for the input typed so far (`line`, `cursor` in characters); none unless its shell
   * waits for input. `word`: the word they replace, as typed; `text`: unquoted. */
  termComplete: (window: string, term: number, line: string, cursor: number) => invoke<{ word: string; text: string; items: TermSuggestion[] }>("term_complete", { window, term, line, cursor }),
  /** Writes an accepted suggestion, refused once the shell no longer waits for input. */
  termAccept: (id: number, data: string) => invoke<void>("term_accept", { id, data }),
  terminalState: (id: number) => invoke<TermShellState>("terminal_state", { id }),
  revealPath: (workspace: number, path: string) => invoke<void>("reveal_path", { workspace, path }),
  quitApp: () => invoke<void>("quit_app"),
  /** `server`: the editor's channel (`lsp` of `open_document`). */
  lspSend: (window: string, server: string, message: string) => invoke<void>("lsp_send", { window, server, message }),
  lspLines: (window: string, path: string, lines: number[]) => invoke<string[]>("lsp_lines", { window, path, lines }),
  /** A project-wide symbol search: every server running for the project (none is started for it), 2 s at most each. */
  lspWorkspaceSymbols: (window: string, query: string) => invoke<WorkspaceSymbol[]>("lsp_workspace_symbols", { window, query }),
  /** The palette's files: the `limit` best for `query`, from the project root, with the letters to highlight. */
  paletteFiles: (window: string, query: string, limit: number) => invoke<FileHit[]>("palette_files", { window, query, limit }),
  lspDiagnostics: () => invoke<{ server: string; uri: string; diagnostics: LspDiagnostic[] }[]>("lsp_diagnostics"),
  lspServers: () => invoke<{ servers: { server: string; state: LspState }[]; configError: string | null }>("lsp_servers"),
  lspLog: (server: string) => invoke<string>("lsp_log", { server }),
  lspRestart: (server: string) => invoke<void>("lsp_restart", { server }),
  lspInstall: (window: string, server: string, command: string) => invoke<PanelInfo>("lsp_install", { window, server, command }),
  lspModules: () => invoke<LspModule[]>("lsp_modules"),
  lspUpdateModule: (id: string) => invoke<void>("lsp_update_module", { id }),
  lspInstallModule: (id: string) => invoke<void>("lsp_install_module", { id }),
  lspResetModule: (id: string) => invoke<void>("lsp_reset_module", { id }),
  lspOpenModuleDir: (id: string) => invoke<void>("lsp_open_module_dir", { id }),
  cargoRun: (window: string, command: "build" | "check" | "clippy") => invoke<void>("cargo_run", { window, command }),
  cargoStop: (window: string) => invoke<void>("cargo_stop", { window }),
  cargoState: (window: string) => invoke<{ run: CargoRun; output: string } | null>("cargo_state", { window }),
  /** `cargo run | test | bench | fmt …` typed in a new terminal; `cwd`: a folder of the project (default: where Cargo runs). */
  cargoTerminal: (window: string, args: string[], cwd?: string) => invoke<PanelInfo>("cargo_terminal", { window, args, cwd: cwd ?? null }),
  debugState: (window: string) => invoke<DebugState>("debug_state", { window }),
  /** `noDebug`: « Lancer », without the debugger. */
  debugStart: (window: string, name: string, noDebug: boolean) => invoke<StartOutcome>("debug_start", { window, name, noDebug }),
  debugApprove: (window: string, hash: string) => invoke<void>("debug_approve", { window, hash }),
  debugRequest: <T>(session: number, command: string, args: object) => invoke<T>("debug_request", { session, command, arguments: args }),
  debugStop: (session: number) => invoke<void>("debug_stop", { session }),
  debugToggleBreakpoint: (window: string, path: string, line: number) => invoke<void>("debug_toggle_breakpoint", { window, path, line }),
  debugSetBreakpoints: (window: string, path: string, breakpoints: Breakpoint[]) => invoke<void>("debug_set_breakpoints", { window, path, breakpoints }),
  /** For a Node script (`path`) or a Cargo runnable (`cargo`: built first). */
  debugPropose: (window: string, target: { path: string } | { cargo: CargoTarget }) => invoke<DebugProposal>("debug_propose", { window, path: null, cargo: null, ...target }),
  debugAddConfiguration: (window: string, config: LaunchConfig) => invoke<void>("debug_add_configuration", { window, config }),
  gitStatus: (window: string) => invoke<GitInfo>("git_status", { window }),
  gitOutput: (window: string) => invoke<string>("git_output", { window }),
  /** « Sortie › Agents »: the agents' stderr so far, then `agentLog` events. */
  agentsOutput: () => invoke<string>("agents_output"),
  gitLoss: (window: string, op: GitOp) => invoke<GitLoss | null>("git_loss", { window, op }),
  gitCommandLine: (window: string, op: GitOp) => invoke<string>("git_command_line", { window, op }),
  gitRetryInTerminal: (window: string, op: GitOp) => invoke<PanelInfo>("git_retry_in_terminal", { window, op }),
  gitInit: (window: string) => invoke<void>("git_init", { window }),
  gitStagedDiff: (window: string) => invoke<string>("git_staged_diff", { window }),
  gitBranches: (window: string) => invoke<GitBranch[]>("git_branches", { window }),
  gitRemotes: (window: string) => invoke<GitRemote[]>("git_remotes", { window }),
  gitStashes: (window: string) => invoke<GitStash[]>("git_stashes", { window }),
  gitWorktrees: (window: string) => invoke<GitWorktree[]>("git_worktrees", { window }),
  /** `rev`: `HEAD`, `INDEX`, `:1`…`:3` or a commit; `path` from the repository root. */
  gitFileAt: (window: string, rev: string, path: string) => invoke<FileText>("git_file_at", { window, rev, path }),
  /** A file of the project, or one this window chose with `pickCompareFile`. */
  fileTextAt: (window: string, path: string) => invoke<FileText>("file_text_at", { window, path }),
  /** « Comparer avec › Un fichier… »: the core's file dialog (the only way to read a file outside the project). */
  pickCompareFile: (window: string) => invoke<string | null>("pick_compare_file", { window }),
  gitChangedFrom: (window: string, rev: string) => invoke<string[]>("git_changed_from", { window, rev }),
  gitShow: (window: string, oid: string) => invoke<{ body: string; files: { path: string; origPath: string | null; added: number; removed: number; binary: boolean }[] }>("git_show", { window, oid }),
  /** A page of history; `skip: 0` starts again (the core continues the graph from page to page). */
  gitLog: (window: string, query: LogQuery) => invoke<{ commits: GitCommit[]; graph: GraphRow[]; stale: boolean }>("git_log", { window, query }),
  gitWebUrl: (window: string) => invoke<string | null>("git_web_url", { window }),
  gitPr: (window: string) => invoke<PrInfo>("git_pr", { window }),
  /** `gh pr create`; the new pull request's URL. */
  gitPrCreate: (window: string, title: string, body: string, base: string, draft: boolean) => invoke<string>("git_pr_create", { window, title, body, base, draft }),
  /** « Installer GitHub CLI » / « Se connecter »: `PrInfo.install` or `.login` typed in a new terminal. */
  gitGhTerminal: (window: string, command: string) => invoke<PanelInfo>("git_gh_terminal", { window, command }),
  openDiff: (window: string, left: DiffSide, right: DiffSide) => invoke<PanelInfo>("open_diff", { window, left, right }),
  /** Untracked files (relative to the repository root) to the system trash. */
  gitDiscardUntracked: (window: string, paths: string[]) => invoke<void>("git_discard_untracked", { window, paths }),
  gitIgnore: (window: string, path: string) => invoke<void>("git_ignore", { window, path }),
  gitInstallModule: () => invoke<void>("git_install_module"),
  gitInstallSystem: (window: string, command: string) => invoke<PanelInfo>("git_install_system", { window, command }),
  /** Rejects with a `GitMissing`. */
  projectProfile: (window: string) => invoke<ProjectState>("project_profile", { window }),
  /** A detected script's id, or `run:<name>` for a `.absinthe/run.toml` configuration. */
  taskRun: (window: string, id: string) => invoke<TaskOutcome>("task_run", { window, id }),
  taskApprove: (window: string, hash: string) => invoke<void>("task_approve", { window, hash }),
  taskStop: (window: string, id: string) => invoke<void>("task_stop", { window, id }),
  runConfigSave: (window: string, config: RunConfig) => invoke<void>("run_config_save", { window, config }),
  /** A recommended tool's install command (the core's), typed in a new terminal once the user confirmed. */
  toolInstall: (window: string, id: string) => invoke<PanelInfo>("tool_install", { window, id }),
  projectTrustGet: (window: string) => invoke<TrustInfo>("project_trust_get", { window }),
  /** Trusts a folder (the project, its parent, one added in « Réglages › Sécurité »): the servers start again. */
  projectTrustGrant: (path: string) => invoke<void>("project_trust_grant", { path }),
  /** The folder is no longer trusted, nor the entries that covered it. */
  projectTrustRevoke: (path: string) => invoke<void>("project_trust_revoke", { path }),
  agentsSpecs: () => invoke<AgentSpec[]>("agents_specs"),
  sessionNew: (workspace: number, agent: string, title?: string) => invoke<string>("session_new", { workspace, agent, title: title ?? null, mode: null }),
  sessionPrompt: (id: string, blocks: ContentBlock[]) => invoke<void>("session_prompt", { id, blocks }),
  sessionCancel: (id: string) => invoke<void>("session_cancel", { id }),
  sessionSetMode: (id: string, mode: string) => invoke<void>("session_set_mode", { id, mode }),
  sessionStop: (id: string) => invoke<void>("session_stop", { id }),
  sessionRename: (id: string, title: string) => invoke<void>("session_rename", { id, title }),
  /** From any window of the project: the core takes the first answer. */
  sessionAnswer: (id: string, request: unknown, answer: PermissionAnswer) => invoke<void>("session_answer", { id, request, answer }),
  /** Whether `agent/<nom>` was kept (the agent committed in it). */
  sessionResume: (id: string) => invoke<void>("session_resume", { id }),
  sessionForget: (id: string) => invoke<void>("session_forget", { id }),
  sessionClose: (id: string, keepBranch: boolean) => invoke<boolean>("session_close", { id, keepBranch }),
  projectAgentTrustApprove: (workspace: number, files: { path: string; hash: string }[]) => invoke<void>("project_agent_trust_approve", { workspace, files }),
  proposalsList: (session: string) => invoke<FileSummary[]>("proposals_list", { session }),
  proposalsFile: (session: string, path: string) => invoke<ProposalFile>("proposals_file", { session, path }),
  /** `ids`: hunk ids of a text, the proposal's id for a whole file. */
  proposalsUndo: (session: string, window: string, id: number) => invoke<{ local: LocalEdit[]; unsaved: string[] }>("proposals_undo", { session, window, id }),
  proposalsApply: (session: string, window: string, selection: { path: string; ids: string[]; take?: boolean }[]) => invoke<ApplyOutcome>("proposals_apply", { session, window, selection }),
  proposalsReject: (session: string, ids: string[]) => invoke<void>("proposals_reject", { session, ids }),
  gitLocate: () => invoke<{ program: string; version: [number, number, number]; source: "user" | "system" | "module" }>("git_locate"),
};

/** A connected SSH host (`ssh_status`): `state` is `connected` or `reconnecting`. */
export interface SshHost { alias: string; state: "connected" | "reconnecting" | "offline"; message: string | null; projects: number }

export interface SshInspect { processes: { pid: number; cpu: number; mem: number; command: string }[]; ports: { port: number; address: string; process: string | null }[]; forwards: [number, number][] }
