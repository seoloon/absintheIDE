import { useEffect, useState } from "react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitWorktree } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { baseName, joinPath, parentPath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { Section } from "./ChangesList";
import { useGit, type GitStatus } from "./gitStore";
import { AppWindow, FolderPlus, Sparkles, Trash2 } from "lucide-react";
import { agentBadge, agentName, selectSession, useAgents } from "../agents/agentsStore";

const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
const sameFolder = (a: string, b: string) => norm(a) === norm(b);

/** « Worktrees » (jet-01: a dot, the folder's name, « actuel »): ouvrir dans une nouvelle fenêtre, ajouter, supprimer
 * (its changes named first). Read again with each status. */
export function WorktreeList({ status, root }: { status: GitStatus; root: string }) {
  const { windowLabel, showPanel } = useWorkbench();
  const agents = useAgents();
  // A worktree an agent session works in: its badge, and its session instead of a bare « Supprimer ».
  const sessionOf = (w: GitWorktree) => agents.all.find((s) => s.copy.kind.type === "worktree" && sameFolder(s.copy.root, w.path));
  const run = useRunOp();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const [worktrees, setWorktrees] = useState<GitWorktree[]>([]);
  // Only a write (add, remove) or a branch change moves them: read again then, not on each status.
  const { done } = useGit();
  useEffect(() => void core.gitWorktrees(windowLabel).then(setWorktrees, () => setWorktrees([])), [done, status.branch, windowLabel]);

  const add = async () => {
    const branch = await dialogs.prompt({ title: "Ajouter un worktree", body: "Une nouvelle branche, extraite dans un dossier à côté du dépôt.", label: "Branche", confirmLabel: "Suivant" });
    if (!branch) return;
    const path = await dialogs.prompt({ title: "Dossier du worktree", label: "Chemin", initialValue: joinPath(parentPath(root), `${baseName(root)}-${branch.replace(/[\/]/g, "-")}`), confirmLabel: "Ajouter" });
    if (path) void run({ kind: "worktreeAdd", path, branch, create: true });
  };
  const open = (w: GitWorktree) => void core.openProject(w.path, null, "newWindow").catch(fail);
  const items = (w: GitWorktree): MenuEntry[] => [
    { type: "item", icon: AppWindow, key: "open", label: "Ouvrir dans une nouvelle fenêtre", disabled: w.current, onSelect: () => open(w) },
    { type: "item", icon: FolderPlus, key: "add", label: "Ajouter un worktree…", onSelect: () => void add() },
    ...(sessionOf(w) ? [
      { type: "separator", key: "s" } as MenuEntry,
      { type: "item", icon: Sparkles, key: "session", label: "Ouvrir la session de l’agent", onSelect: () => { selectSession(sessionOf(w)!.id); showPanel("agentConversation"); } } as MenuEntry,
    ] : w.current ? [] : [
      { type: "separator", key: "s" } as MenuEntry,
      { type: "item", icon: Trash2, key: "rm", label: "Supprimer", danger: true, onSelect: () => void run({ kind: "worktreeRemove", path: w.path, force: true }) } as MenuEntry,
    ]),
  ];
  return (
    <Section
      title="Worktrees"
      count={worktrees.length}
      action={<button type="button" className="normal-case tracking-normal hover:text-text" onClick={() => void add()}>Ajouter…</button>}
    >
      {worktrees.map((w) => (
        <div
          key={w.path}
          role="listitem"
          tabIndex={0}
          title={w.path}
          onDoubleClick={() => !w.current && open(w)}
          onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, items(w)); }}
          className="flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pl-7 pr-2.5 text-[12.5px] hover:bg-surface-hover"
        >
          <span className={`size-1.5 shrink-0 rounded-full ${w.current ? "bg-accent" : "bg-accent-2"}`} />
          <span className="min-w-0 truncate">{baseName(w.path)}</span>
          {sessionOf(w) && <span title={`Session « ${sessionOf(w)!.title} » (${agentName(sessionOf(w)!.agent)})`} className="shrink-0 rounded-[4px] border border-border px-1 font-mono text-[9.5px] font-semibold text-text-muted">{agentBadge(sessionOf(w)!.agent)}</span>}
          {w.current ? <span className="text-[11px] text-text-muted">actuel</span> : w.branch && <span className="min-w-0 truncate text-[11px] text-text-muted">{w.branch}</span>}
        </div>
      ))}
      {menu.element}
    </Section>
  );
}
