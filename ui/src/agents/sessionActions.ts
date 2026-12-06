// What the dashboard, the conversation's header and the palette do to a session: one declaration each (preflight M10: a
// visible entry point, not only a right-click menu).
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import type { Fail } from "../lib/clipboard";
import { filesToReview, agentsState, conversationOf, ensureHistory, type SessionInfo } from "./agentsStore";
import { startSession } from "./actions";
import { waitReady } from "./fixActions";
import { contextText } from "./contextText";

const message = (e: unknown) => (e as { message?: string })?.message ?? e;

export const isOpen = (s: SessionInfo) => s.state.state !== "finished";
/** « Arrêter » ends the agent's process (the session stays, « Reprendre » loads it again). */
export const canStop = (s: SessionInfo) => s.pid !== null && isOpen(s);
/** « Reprendre »: a session whose agent stopped, that can load its conversation again. */
export const canResume = (s: SessionInfo) => s.pid === null && isOpen(s) && s.resumable;

export function renameSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo) {
  return dialogs.prompt({ title: "Renommer la session", label: "Titre", initialValue: s.title, confirmLabel: "Renommer" })
    .then((t) => { if (t) return core.sessionRename(s.id, t); }).catch((e) => fail(message(e)));
}

export const stopSession = (fail: Fail, s: SessionInfo) => core.sessionStop(s.id).catch((e) => fail(message(e)));
export const resumeSession = (fail: Fail, s: SessionInfo) => core.sessionResume(s.id).catch((e) => fail(message(e)));

/** « Clore la session »: the files still to review are counted first (conception §4.5). */
export async function closeSession(dialogs: DialogsValue, fail: Fail, s: SessionInfo) {
  const n = filesToReview(agentsState(), s.id);
  const ok = await dialogs.confirm({
    title: `Clore la session « ${s.title} » ?`,
    body: `${n ? `${n} fichier${n > 1 ? "s" : ""} à relire ser${n > 1 ? "ont" : "a"} perdu${n > 1 ? "s" : ""}. ` : ""}La copie de session est supprimée ; la branche de l’agent est gardée s’il y a fait des commits. L’historique reste consultable.`,
    confirmLabel: "Clore la session",
  });
  if (ok !== true) return;
  // A worktree's branch is deleted with it unless the agent committed: the user may want it anyway.
  const keep = s.copy.kind.type === "worktree" && (await dialogs.confirm({ title: "Garder la branche ?", body: `La branche ${s.copy.kind.branch ?? "de l’agent"} est supprimée avec la copie si l’agent n’y a rien commité. La garder quand même ?`, confirmLabel: "Garder la branche", destructive: false })) === true;
  try {
    const kept = await core.sessionClose(s.id, keep);
    if (kept && s.copy.kind.type === "worktree") {
      await dialogs.confirm({ title: "Branche gardée", body: `L’agent a fait des commits dans ${s.copy.kind.branch ?? "sa branche"} : elle est gardée.`, confirmLabel: "Fermer", destructive: false });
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
    const id = await startSession(dialogs, s.workspace, s.agent, `${s.title} (suite)`);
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
  const ok = await dialogs.confirm({ title: `Supprimer l’historique de « ${s.title} » ?`, body: "La conversation de cette session est supprimée définitivement.", confirmLabel: "Supprimer" });
  if (ok === true) await core.sessionForget(s.id).catch((e) => fail(message(e)));
}
