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
      title: "Installer Git pour AbsintheIDE ?",
      body: "MinGit (Git pour Windows minimal, environ 50 Mo) est téléchargé depuis sa publication officielle, vérifié par son empreinte SHA-256, puis installé dans le dossier des données de l’IDE. Rien n’est installé dans le système ; il apparaît dans Réglages › Modules.",
      confirmLabel: "Télécharger et installer",
      destructive: false,
    });
    if (ok !== true) return;
    setInstalling(true);
    await core.gitInstallModule().catch(fail);
    setInstalling(false);
  };
  const forSystem = async () => {
    const ok = await dialogs.confirm({
      title: "Installer Git sur le système ?",
      body: (
        <div className="flex flex-col gap-2">
          <p>Cette commande est tapée dans un nouveau terminal, où vous suivez l’installation :</p>
          <code className="selectable rounded-md bg-surface-raised px-2 py-1 font-mono text-[12px]">{info.systemInstall}</code>
        </div>
      ),
      confirmLabel: "Ouvrir le terminal",
      destructive: false,
    });
    if (ok === true) void core.gitInstallSystem(windowLabel, info.systemInstall).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
  };
  return (
    <div className="flex flex-col gap-3 px-3.5 py-3 text-[12.5px]">
      <p className="font-medium">{old ? `Git ${old.version.join(".")} est trop ancien` : "Git n’est pas installé"}</p>
      <p className="text-text-muted">{old ? "AbsintheIDE a besoin de Git 2.40 ou plus récent." : "AbsintheIDE utilise la commande git : vos réglages, identifiants et hooks s’appliquent."}</p>
      {!isMac && (
        <Button size="sm" disabled={installing} onClick={() => void forIde()}>
          {installing && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}Installer Git pour AbsintheIDE
        </Button>
      )}
      <Button size="sm" variant="secondary" onClick={() => void forSystem()}>Installer Git sur le système</Button>
      <p className="text-[11.5px] text-text-muted">Un autre git ? Réglages › Git › Chemin de git.</p>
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
    const name = await dialogs.prompt({ title: "Nouvelle branche", label: "Nom", confirmLabel: "Créer et basculer" });
    if (name) void run({ kind: "checkout", target: "HEAD", create: name });
  };
  const more: MenuEntry[] = [
    { type: "item", icon: Download, key: "fetch", label: "Fetch", onSelect: () => void run({ kind: "fetch", remote: null, prune: false }) },
    { type: "item", icon: ArrowDown, key: "pull", label: "Pull", onSelect: pull },
    { type: "item", icon: ArrowUp, key: "push", label: "Push", onSelect: push },
    { type: "item", icon: Archive, key: "stash", label: "Stash", onSelect: () => stash(false) },
    { type: "item", icon: FolderArchive, key: "stashU", label: "Stash avec les fichiers non suivis", onSelect: () => stash(true) },
    { type: "separator", key: "s" },
    amendEntry(amend, setAmend),
    { type: "item", icon: GitBranch, key: "branch", label: "Branche…", onSelect: () => void newBranch() },
    { type: "item", icon: Cloud, key: "remotes", label: "Remotes…", onSelect: () => setRemotesOpen(true) },
    { type: "separator", key: "s2" },
    { type: "item", icon: History, key: "history", label: "Historique", shortcut: shortcut("gitHistory"), onSelect: history },
    { type: "item", icon: Braces, key: "out", label: "Ouvrir la sortie Git", onSelect: () => { selectOutput(GIT_OUTPUT); showPanel("output"); } },
  ];

  let body: React.ReactNode;
  if (!info?.ready) body = <p className="px-3.5 py-2 text-xs text-text-muted">Chargement…</p>;
  else if (info.restricted) body = (
    <div className="flex flex-col items-start gap-2 px-3.5 py-2 text-xs text-text-muted">
      <p>Git est désactivé en mode restreint : la configuration d’un dépôt peut lancer des programmes. Git tapé dans un terminal reste le vôtre.</p>
      <Button size="sm" variant="primary" onClick={trust}>Faire confiance</Button>
    </div>
  );
  else if (info.missing) body = <GitMissingView info={info} />;
  else if (info.error) body = <p className="selectable whitespace-pre-wrap break-words px-3.5 py-2 text-xs text-danger">Git refuse ce dépôt : {info.error}</p>;
  else if (!status || !g || !info.root) body = (
    <div className="flex flex-col items-start gap-2 px-3.5 py-2 text-xs text-text-muted">
      <p>Ce projet n’est pas dans un dépôt Git. Les sessions d’agent y travaillent sur une copie complète du dossier ; un dépôt Git la rend légère et permet de suivre leurs changements.</p>
      <Button size="sm" variant="primary" onClick={() => void core.gitInit(windowLabel).catch(fail)}>Initialiser un dépôt Git</Button>
    </div>
  );
  else {
    body = (
      <>
        <div className="flex flex-col gap-2 px-3 pb-3">
          <BranchPicker align="start" trigger={(open) => (
            <button type="button" onClick={open} className={`${small} h-[34px] justify-start gap-2 px-2.5`}>
              <GitBranch size={14} strokeWidth={1.75} className="shrink-0" />
              <span className="min-w-0 flex-1 truncate text-left text-[12.5px]">{status.branch ?? `HEAD détaché (${status.oid?.slice(0, 7) ?? "?"})`}</span>
              {remote && <span className="font-mono text-[11px] text-text-muted">{remote}</span>}
              <ChevronDown size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            </button>
          )} />
          <div className="grid grid-cols-3 gap-1.5">
            <Tooltip label={status.behind ? `Pull (${status.behind} commit${status.behind > 1 ? "s" : ""} à récupérer)` : "Pull"}>
              <button type="button" disabled={busy} onClick={pull} className={small}><ArrowDown size={14} strokeWidth={1.75} className="shrink-0" />Pull{status.behind > 0 && <Count n={status.behind} />}</button>
            </Tooltip>
            <Tooltip label={status.upstream ? "Push" : "Push (pas encore de branche distante : le panneau proposera de la publier)"}>
              <button type="button" disabled={busy} onClick={push} className={small}><ArrowUp size={14} strokeWidth={1.75} className="shrink-0" />Push{status.ahead > 0 && <Count n={status.ahead} />}</button>
            </Tooltip>
            <Tooltip label="Remiser les modifications (stash)">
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
          <Tooltip label="Arrêter l’opération Git en cours" side="bottom">
            <button type="button" onClick={() => void cancelRunning().catch(fail)} className="flex h-6 items-center gap-1 rounded-md px-1.5 normal-case tracking-normal text-text-muted hover:bg-surface-hover hover:text-text">
              <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />Annuler
            </button>
          </Tooltip>
        )}
        {status && (
          <Tooltip label="Historique" shortcut={shortcut("gitHistory")} side="bottom">
            <IconButton aria-label="Historique" size="sm" variant="ghost" {...toolDrag("history")} onClick={history}><History size={14} strokeWidth={1.75} /></IconButton>
          </Tooltip>
        )}
        <Tooltip label="Actualiser" side="bottom">
          <IconButton aria-label="Actualiser" size="sm" variant="ghost" onClick={refreshGit}><RefreshCw size={14} strokeWidth={1.75} /></IconButton>
        </Tooltip>
        {status && (
          <DropdownMenu
            items={more}
            align="end"
            label="Plus d’actions Git"
            trigger={(open) => (
              <Tooltip label="Plus d’actions" side="bottom">
                <IconButton aria-label="Plus d’actions Git" size="sm" variant="ghost" onClick={(e) => { void core.gitRemotes(windowLabel).then(setRemotes, fail); open(e); }}>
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
