import { useCallback } from "react";
import { useDialogs } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { startOp, type GitOp } from "./gitStore";
import { tr, trn } from "../lib/i18n.ts";

type Dialogs = ReturnType<typeof useDialogs>;

/** The confirmation's title and button, by operation (conception §2.5: the loss is named). */
function wording(op: GitOp): [string, string] {
  switch (op.kind) {
    case "discard": return [op.paths.length === 1 ? tr("confirmLoss.discard_changes_to", { value: op.paths[0] }) : tr("confirmLoss.discard_changes"), tr("confirmLoss.discard")];
    case "deleteBranch": return [tr("confirmLoss.delete_branch", { name: op.name }), tr("confirmLoss.delete")];
    case "stashDrop": return [tr("confirmLoss.drop_stash", { index: op.index }), tr("confirmLoss.drop")];
    case "worktreeRemove": return [tr("confirmLoss.remove_this_worktree"), tr("confirmLoss.remove")];
    case "checkout": return [tr("confirmLoss.switch_to", { value: /^[0-9a-f]{40}$/.test(op.target) ? op.target.slice(0, 7) : op.target }), tr("confirmLoss.switch")];
    case "reset": return [tr("confirmLoss.reset_the_branch_to", { value: op.to.slice(0, 7), mode: op.mode }), tr("confirmLoss.reset")];
    case "removeRemote": return [tr("confirmLoss.remove_remote", { name: op.name }), tr("confirmLoss.remove")];
    case "push": return [tr("confirmLoss.push_with_force_with_lease"), tr("confirmLoss.push")];
    case "takeSide": return [tr(op.side === "ours" ? "confirmLoss.take_ours" : "confirmLoss.take_theirs"), tr("confirmLoss.replace")];
    default: return [tr("confirmLoss.continue"), tr("confirmLoss.continue_2")];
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
          {loss.files.length > shown.length && <li>{tr("confirmLoss.and")}{" "}{loss.files.length - shown.length}{" "}{tr("confirmLoss.more")}</li>}
        </ul>
      )}
    </div>
  );
  return (await dialogs.confirm({ title, body, confirmLabel })) === true;
}

/** « Marquer comme résolu » while conflict markers remain (`count`; `null`: the file could not be read): `true` to go
 * on (« Marquer quand même »). */
export async function confirmMarkers(dialogs: Dialogs, count: number | null): Promise<boolean> {
  if (count === 0) return true;
  const ok = await dialogs.confirm({
    title: count === null ? tr("confirmLoss.cannot_check_the_conflict_markers") : trn("confirmLoss.markers_left", count),
    body: tr("confirmLoss.its_markers_would_be_saved"),
    confirmLabel: tr("confirmLoss.mark_anyway"),
  });
  return ok === true;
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
