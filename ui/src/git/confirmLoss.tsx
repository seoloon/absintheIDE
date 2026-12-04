import { useCallback } from "react";
import { useDialogs } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { startOp, type GitOp } from "./gitStore";

type Dialogs = ReturnType<typeof useDialogs>;

/** The confirmation's title and button, by operation (conception §2.5: the loss is named). */
function wording(op: GitOp): [string, string] {
  switch (op.kind) {
    case "discard": return [op.paths.length === 1 ? `Rejeter les modifications de « ${op.paths[0]} » ?` : "Rejeter les modifications ?", "Rejeter"];
    case "deleteBranch": return [`Supprimer la branche « ${op.name} » ?`, "Supprimer"];
    case "stashDrop": return [`Supprimer stash@{${op.index}} ?`, "Supprimer"];
    case "worktreeRemove": return ["Supprimer ce worktree ?", "Supprimer"];
    case "checkout": return [`Basculer sur ${op.target} ?`, "Basculer"];
    case "push": return ["Pousser avec --force-with-lease ?", "Pousser"];
    default: return ["Continuer ?", "Continuer"];
  }
}

/** Asks before a write that loses something (`git_loss`: files, commits, a stash, a detached HEAD); `true` when it
 * loses nothing. */
export async function confirmGitLoss(dialogs: Dialogs, windowLabel: string, op: GitOp): Promise<boolean> {
  const loss = await core.gitLoss(windowLabel, op);
  if (!loss) return true;
  const [title, confirmLabel] = wording(op);
  const shown = loss.files.slice(0, 12);
  const body = (
    <div className="flex flex-col gap-2">
      <p>{loss.description}</p>
      {shown.length > 0 && (
        <ul className="selectable max-h-48 overflow-auto font-mono text-[12px] text-text-muted">
          {shown.map((f) => <li key={f}>{f}</li>)}
          {loss.files.length > shown.length && <li>… et {loss.files.length - shown.length} autre(s)</li>}
        </ul>
      )}
    </div>
  );
  return (await dialogs.confirm({ title, body, confirmLabel })) === true;
}

/** Runs Git writes from the window: confirmed first when they lose something; their failures reach the banner. */
export function useRunOp(): (op: GitOp) => Promise<number | null> {
  const { windowLabel } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  return useCallback(async (op: GitOp) => {
    try {
      if (!(await confirmGitLoss(dialogs, windowLabel, op))) return null;
      return await startOp(op);
    } catch (e) {
      void fail(e);
      return null;
    }
  }, [dialogs, fail, windowLabel]);
}
