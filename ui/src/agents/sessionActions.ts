// What the dashboard, the conversation's header and the palette do to a session: one declaration each (preflight M10: a
// visible entry point, not only a right-click menu).
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import type { Fail } from "../lib/clipboard";
import { filesToReview, agentsState, conversationOf, ensureHistory, type SessionInfo } from "./agentsStore";
import { startSession } from "./actions";
import { waitReady } from "./fixActions";
import { contextText } from "./contextText";
import { tr, trn } from "../lib/i18n.ts";

const message = (e: unknown) => (e as { message?: string })?.message ?? e;

export const isOpen = (s: SessionInfo) => s.state.state !== "finished";
/** « Arrêter » ends the agent's process (the session stays, « Reprendre » loads it again). */
export const canStop = (s: SessionInfo) => s.pid !== null && isOpen(s);
/** « Reprendre »: a session whose agent stopped, that can load its conversation again. */
export const canResume = (s: SessionInfo) => s.pid === null && isOpen(s) && s.resumable;

export function renameSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo) {
  return dialogs.prompt({ title: tr("sessionActions.rename_session"), label: tr("sessionActions.title"), initialValue: s.title, confirmLabel: tr("sessionActions.rename") })
    .then((t) => { if (t) return core.sessionRename(s.id, t); }).catch((e) => fail(message(e)));
}

export const stopSession = (fail: Fail, s: SessionInfo) => core.sessionStop(s.id).catch((e) => fail(message(e)));
export const resumeSession = (fail: Fail, s: SessionInfo) => core.sessionResume(s.id).catch((e) => fail(message(e)));

/** « Clore la session »: the files still to review are counted first (conception §4.5). */
export async function closeSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo) {
  const n = filesToReview(agentsState(), s.id);
  const ok = await dialogs.confirm({
    title: tr("sessionActions.close_session", { title: s.title }),
    body: `${n ? trn("sessionActions.lost", n) : ""}${tr("sessionActions.copy_removed")}`,
    confirmLabel: tr("sessionActions.close_session_2"),
  });
  if (ok !== true) return;
  // A worktree's branch is deleted with it unless the agent committed: the user may want it anyway.
  const keep = s.copy.kind.type === "worktree" && (await dialogs.confirm({ title: tr("sessionActions.keep_the_branch"), body: tr("sessionActions.the_branch_is_deleted_with", { value: s.copy.kind.branch ?? tr("sessionActions.of_the_agent") }), confirmLabel: tr("sessionActions.keep_branch"), destructive: false })) === true;
  try {
    const kept = await core.sessionClose(s.id, keep);
    if (kept && s.copy.kind.type === "worktree") {
      await dialogs.confirm({ title: tr("sessionActions.branch_kept"), body: tr("sessionActions.the_agent_made_commits_in", { value: s.copy.kind.branch ?? tr("sessionActions.its_branch") }), confirmLabel: tr("sessionActions.close"), destructive: false });
    }
  } catch (e) {
    fail(message(e));
  }
}

/** « Nouvelle session avec ce contexte »: the same agent, in a new session told what the earlier one said and left. */
export async function continueInNewSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo, showPanel: () => void) {
  try {
    ensureHistory(s.id);
    for (let i = 0; i < 30 && !conversationOf(s.id).blocks.length; i++) await new Promise((r) => setTimeout(r, 100));
    const files = (agentsState().changes[s.id] ?? []).map((f) => f.path);
    const id = await startSession(dialogs, s.workspace, s.agent, tr("sessionActions.continued", { title: s.title }));
    if (!id) return;
    showPanel();
    await waitReady(id);
    await core.sessionPrompt(id, [{ type: "text", text: contextText(s, conversationOf(s.id).blocks as never, files) }]);
  } catch (e) {
    fail(message(e));
  }
}

/** « Supprimer l'historique » of a closed session. */
export async function forgetSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo) {
  const ok = await dialogs.confirm({ title: tr("sessionActions.delete_the_history_of", { title: s.title }), body: tr("sessionActions.this_session_s_conversation_is"), confirmLabel: tr("sessionActions.delete") });
  if (ok === true) await core.sessionForget(s.id).catch((e) => fail(message(e)));
}
