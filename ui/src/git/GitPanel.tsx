import { toolDrag } from "../dock/toolDnd";
import { useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { Archive, ArrowDown, ArrowUp, Braces, ChevronDown, Cloud, Download, Ellipsis, FolderArchive, GitBranch, History, LoaderCircle, RefreshCw } from "lucide-react";
import { Button, DropdownMenu, IconButton, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitRemote } from "../lib/core";
import { useShortcutLabel } from "../workbench/shortcuts";
import { useFail } from "../lib/clipboard";
import { settings } from "../lib/settings";
import { Tooltip } from "../lib/Tooltip";
import { isMac } from "../workbench/keymap";
import { selectOutput } from "../lsp/ServerStatus";
import { useWorkbench } from "../workbench/context";
import { BranchPicker } from "./BranchPicker";
import { ChangesList } from "./ChangesList";
import { amendEntry, CommitBox } from "./CommitBox";
import { GitBanner } from "./GitBanner";
import { RemotesDialog } from "./RemotesDialog";
import { StashList } from "./StashList";
import { WorktreeList } from "./WorktreeList";
import { useRunOp } from "./confirmLoss";
import { cancelRunning, GIT_OUTPUT, groups, refreshGit, setHistoryPath, useGit, type GitInfo } from "./gitStore";
import { PanelHeading } from "../dock/PanelHeading";
import { useTrustActions } from "../workbench/TrustBanner";
import { tr, trn } from "../lib/i18n.ts";

const small = "flex h-7 items-center justify-center gap-1.5 rounded-lg border border-border bg-surface-raised px-2.5 text-[12px] font-medium text-text whitespace-nowrap hover:bg-surface-hover disabled:opacity-50";

/** « Git n'est pas installé » (conception §2.1): MinGit for the IDE (Windows), or the system's install command typed
 * in a visible terminal, each after confirmation. */
function GitMissingView({ info }: { info: GitInfo }) {
  const { windowLabel, dock } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const [installing, setInstalling] = useState(false);
  const old = info.missing?.kind === "tooOld" ? info.missing : null;
  const forIde = async () => {
    const ok = await dialogs.confirm({
      title: tr("gitPanel.install_git_for_absintheide"),
      body: tr("gitPanel.mingit_a_minimal_git_for"),
      confirmLabel: tr("gitPanel.download_and_install"),
      destructive: false,
    });
    if (ok !== true) return;
    setInstalling(true);
    await core.gitInstallModule().catch(fail);
    setInstalling(false);
  };
  const forSystem = async () => {
    const ok = await dialogs.confirm({
      title: tr("gitPanel.install_git_on_the_system"),
      body: (
        <div className="flex flex-col gap-2">
          <p>{tr("gitPanel.this_command_is_typed_in")}</p>
          <code className="selectable rounded-md bg-surface-raised px-2 py-1 font-mono text-[12px]">{info.systemInstall}</code>
        </div>
      ),
      confirmLabel: tr("gitPanel.open_terminal"),
      destructive: false,
    });
    if (ok === true) void core.gitInstallSystem(windowLabel, info.systemInstall).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
  };
  return (
    <div className="flex flex-col gap-3 px-3.5 py-3 text-[12.5px]">
      <p className="font-medium">{old ? tr("gitPanel.git_is_too_old", { value: old.version.join(".") }) : tr("gitPanel.git_is_not_installed")}</p>
      <p className="text-text-muted">{old ? tr("gitPanel.absintheide_needs_git_2_40") : tr("gitPanel.absintheide_uses_the_git_command")}</p>
      {!isMac && (
        <Button size="sm" disabled={installing} onClick={() => void forIde()}>
          {installing && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}{tr("gitPanel.install_git_for_absintheide_2")}
        </Button>
      )}
      <Button size="sm" variant="secondary" onClick={() => void forSystem()}>{tr("gitPanel.install_git_on_the_system_2")}</Button>
      <p className="text-[11.5px] text-text-muted">{tr("gitPanel.another_git_settings_git_git")}</p>
    </div>
  );
}

/** « Git » (jet-01 Git, left column): branch and remote, Pull · Push · Stash, the commit message, the changes,
 * stashes and worktrees. */
export function GitPanel(props: IDockviewPanelProps) {
  const { windowLabel, showPanel } = useWorkbench();
  const { info, running } = useGit();
  const dialogs = useDialogs();
  const fail = useFail();
  const run = useRunOp();
  const { trust } = useTrustActions();
  const [remotes, setRemotes] = useState<GitRemote[]>([]);
  const [amend, setAmend] = useState(false);
  const [remotesOpen, setRemotesOpen] = useState(false);
  const shortcut = useShortcutLabel();
  const history = () => { setHistoryPath(null); showPanel("history"); };
  const status = info?.status ?? null;
  // One write at a time from the panel (a double click would queue a second commit or push).
  const busy = running > 0;
  const hasRepo = status !== null;
  useEffect(() => { if (hasRepo) void core.gitRemotes(windowLabel).then(setRemotes, () => {}); }, [hasRepo, status?.upstream, windowLabel]);
  const g = status ? groups(status.entries) : null;
  const remote = status?.upstream?.split("/")[0] ?? remotes[0]?.name ?? null;

  const pull = () => void run({ kind: "pull", remote: null, strategy: null });
  const push = () => void run({ kind: "push", remote: null, setUpstream: false, forceWithLease: settings().gitForceWithLease });
  const stash = (includeUntracked: boolean) => void run({ kind: "stashPush", message: null, includeUntracked, paths: [] });
  const newBranch = async () => {
    const name = await dialogs.prompt({ title: tr("gitPanel.new_branch"), label: tr("gitPanel.name"), confirmLabel: tr("gitPanel.create_and_switch") });
    if (name) void run({ kind: "checkout", target: "HEAD", create: name });
  };
  const more: MenuEntry[] = [
    { type: "item", icon: Download, key: "fetch", label: "Fetch", onSelect: () => void run({ kind: "fetch", remote: null, prune: false }) },
    { type: "item", icon: ArrowDown, key: "pull", label: "Pull", onSelect: pull },
    { type: "item", icon: ArrowUp, key: "push", label: "Push", onSelect: push },
    { type: "item", icon: Archive, key: "stash", label: "Stash", onSelect: () => stash(false) },
    { type: "item", icon: FolderArchive, key: "stashU", label: tr("gitPanel.stash_with_untracked_files"), onSelect: () => stash(true) },
    { type: "separator", key: "s" },
    amendEntry(amend, setAmend),
    { type: "item", icon: GitBranch, key: "branch", label: tr("gitPanel.branch"), onSelect: () => void newBranch() },
    { type: "item", icon: Cloud, key: "remotes", label: "Remotes…", onSelect: () => setRemotesOpen(true) },
    { type: "separator", key: "s2" },
    { type: "item", icon: History, key: "history", label: tr("gitPanel.history"), shortcut: shortcut("gitHistory"), onSelect: history },
    { type: "item", icon: Braces, key: "out", label: tr("gitPanel.open_git_output"), onSelect: () => { selectOutput(GIT_OUTPUT); showPanel("output"); } },
  ];

  let body: React.ReactNode;
  if (!info?.ready) body = <p className="px-3.5 py-2 text-xs text-text-muted">{tr("gitPanel.loading")}</p>;
  else if (info.restricted) body = (
    <div className="flex flex-col items-start gap-2 px-3.5 py-2 text-xs text-text-muted">
      <p>{tr("gitPanel.git_is_disabled_in_restricted")}</p>
      <Button size="sm" variant="primary" onClick={trust}>{tr("gitPanel.trust")}</Button>
    </div>
  );
  else if (info.missing) body = <GitMissingView info={info} />;
  else if (info.error) body = <p className="selectable whitespace-pre-wrap break-words px-3.5 py-2 text-xs text-danger">{tr("gitPanel.git_refuses_this_repository")}{" "}{info.error}</p>;
  else if (!status || !g || !info.root) body = (
    <div className="flex flex-col items-start gap-2 px-3.5 py-2 text-xs text-text-muted">
      <p>{tr("gitPanel.this_project_is_not_in")}</p>
      <Button size="sm" variant="primary" onClick={() => void core.gitInit(windowLabel).catch(fail)}>{tr("gitPanel.initialize_a_git_repository")}</Button>
    </div>
  );
  else {
    body = (
      <>
        <div className="flex flex-col gap-2 px-3 pb-3">
          <BranchPicker align="start" trigger={(open) => (
            <button type="button" onClick={open} className={`${small} h-[34px] justify-start gap-2 px-2.5`}>
              <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />
              <span className="min-w-0 flex-1 truncate text-left text-[12.5px]">{status.branch ?? tr("gitPanel.detached_head", { value: status.oid?.slice(0, 7) ?? "?" })}</span>
              {remote && <span className="font-mono text-[11px] text-text-muted">{remote}</span>}
              <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            </button>
          )} />
          <div className="grid grid-cols-3 gap-1.5">
            <Tooltip label={status.behind ? trn("gitPanel.pull_behind", status.behind) : "Pull"}>
              <button type="button" disabled={busy} onClick={pull} className={small}><ArrowDown size={14} strokeWidth={1.75} className="shrink-0" />Pull{status.behind > 0 && <Count n={status.behind} />}</button>
            </Tooltip>
            <Tooltip label={status.upstream ? "Push" : tr("gitPanel.push_no_remote_branch_yet")}>
              <button type="button" disabled={busy} onClick={push} className={small}><ArrowUp size={14} strokeWidth={1.75} className="shrink-0" />Push{status.ahead > 0 && <Count n={status.ahead} />}</button>
            </Tooltip>
            <Tooltip label={tr("gitPanel.stash_changes")}>
              <button type="button" disabled={busy} onClick={() => stash(false)} className={small}>Stash</button>
            </Tooltip>
          </div>
          <CommitBox staged={g.staged.length} amend={amend} setAmend={setAmend} busy={busy} />
        </div>
        <GitBanner status={status} />
        <div className="min-h-0 flex-1 overflow-auto border-t border-border px-1.5 py-2">
          <ChangesList status={status} root={info.root} />
          <StashList status={status} />
          <WorktreeList status={status} root={info.root} />
        </div>
      </>
    );
  }

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">Git</span>
        {running > 0 && (
          <Tooltip label={tr("gitPanel.stop_the_running_git_operation")} side="bottom">
            <button type="button" onClick={() => void cancelRunning().catch(fail)} className="flex h-6 items-center gap-1 rounded-md px-1.5 normal-case tracking-normal text-text-muted hover:bg-surface-hover hover:text-text">
              <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />{tr("gitPanel.cancel")}
            </button>
          </Tooltip>
        )}
        {status && (
          <Tooltip label={tr("gitPanel.history")} shortcut={shortcut("gitHistory")} side="bottom">
            <IconButton aria-label={tr("gitPanel.history")} size="sm" variant="ghost" {...toolDrag("history")} onClick={history}><History size={14} strokeWidth={1.75} /></IconButton>
          </Tooltip>
        )}
        <Tooltip label={tr("gitPanel.refresh")} side="bottom">
          <IconButton aria-label={tr("gitPanel.refresh")} size="sm" variant="ghost" onClick={refreshGit}><RefreshCw size={14} strokeWidth={1.75} /></IconButton>
        </Tooltip>
        {status && (
          <DropdownMenu
            items={more}
            align="end"
            label={tr("gitPanel.more_git_actions")}
            trigger={(open) => (
              <Tooltip label={tr("gitPanel.more_actions")} side="bottom">
                <IconButton aria-label={tr("gitPanel.more_git_actions")} size="sm" variant="ghost" onClick={(e) => { void core.gitRemotes(windowLabel).then(setRemotes, fail); open(e); }}>
                  <Ellipsis size={14} strokeWidth={1.75} />
                </IconButton>
              </Tooltip>
            )}
          />
        )}
      </PanelHeading>
      {body}
      {remotesOpen && <RemotesDialog onClose={() => setRemotesOpen(false)} />}
    </div>
  );
}

function Count({ n }: { n: number }) {
  return <span className="flex h-4 items-center rounded-full border border-border px-1.5 text-[10px] font-semibold text-text-muted">{n}</span>;
}
