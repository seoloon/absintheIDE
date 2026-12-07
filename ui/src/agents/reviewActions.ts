// The review of a session's proposal in the Diff panel (conception phase 4 §4.4): a block of the diff is one of the
// core's blocks (`proposals_file`), accepted (applied to the working copy, undoable if the file is open) or rejected
// (nothing changes, it comes back only if the agent changes it again).
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { applyLocally } from "../lsp/applyEdit";
import { flushAll } from "../editor/collab";
import { ACCEPTED_EVENT } from "./AcceptedMarks";

import { hunkAt as _h, type Hunk } from "./reviewHunks.ts";
import { tr } from "../lib/i18n.ts";
export { _h as hunkAt };
export type { Hunk };

/** « Accepter » a block. A conflict (the user changed the region since the agent's base) is never applied as is: the
 * dialog names the text it replaces (« Prendre celle de l'agent ») or keeps the user's (`false`: nothing done). */
export async function acceptHunk(dialogs: DialogsValue, windowLabel: string, session: string, path: string, h: Hunk): Promise<boolean> {
  let take = false;
  if (h.conflict) {
    const ok = await dialogs.confirm({
      title: tr("reviewActions.take_the_agent_s_version"),
      body: tr("reviewActions.you_changed_this_region_since", { value: h.userText.slice(0, 400) || tr("reviewActions.nothing") }),
      confirmLabel: tr("reviewActions.take_the_agent_s"),
      destructive: true,
    });
    if (ok !== true) return false;
    take = true;
  }
  return acceptIds(dialogs, windowLabel, session, path, [h.id], take);
}

/** Applies these blocks (or the whole-file proposal) of `path`; what could not be done is shown. */
export async function acceptIds(dialogs: DialogsValue, windowLabel: string, session: string, path: string, ids: string[], take = false): Promise<boolean> {
  // Keystrokes not yet pushed would make the core's versions look stale.
  await flushAll();
  const out = await core.proposalsApply(session, windowLabel, [{ path, ids, take }]);
  if (out.accepted.length) window.dispatchEvent(new Event(ACCEPTED_EVENT));
  const missed: string[] = [];
  for (const l of out.local) if (!(await applyLocally(l).catch(() => false))) missed.push(l.uri);
  const problems = [...out.errors, ...out.unsaved.map((u) => tr("reviewActions.not_saved_left_open", { u })), ...missed.map((u) => tr("reviewActions.changed_meanwhile_not_modified", { u }))];
  if (problems.length) await dialogs.confirm({ title: tr("reviewActions.hunk_partly_accepted"), body: problems.join("\n"), confirmLabel: tr("reviewActions.close"), destructive: false });
  return out.accepted.length > 0;
}

/** « Rejeter » a block (or « Garder la mienne » for a conflict). */
export const rejectHunk = (session: string, h: Hunk) => core.proposalsReject(session, [h.id]);
