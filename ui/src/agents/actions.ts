// What the agent panels do through the core (conception phase 4 §4.4, §6, §8): start a session, send a message, accept
// or reject proposals. Session errors that ask the user something first (`agentConfig`, `tooManyActive`) are asked
// here, then the action is tried again.
import { createElement } from "react";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core, type AgentsError } from "../lib/core";
import { applyLocally } from "../lsp/applyEdit";
import { flushAll } from "../editor/collab";
import { idsOf, selectSession, type FileSummary } from "./agentsStore";
import { tr, trn } from "../lib/i18n.ts";

const asError = (e: unknown): AgentsError => (typeof e === "object" && e && "kind" in e ? (e as AgentsError) : { kind: "message", message: String(e) });

/** Runs `action`; « Ce projet configure l'agent » is shown and approved (then `action` again), other errors shown.
 * `null`: not done. */
export async function withAgentErrors<T>(dialogs: DialogsValue, workspace: number, action: () => Promise<T>): Promise<T | null> {
  for (;;) {
    try {
      return await action();
    } catch (e) {
      const err = asError(e);
      if (err.kind === "agentConfig") {
        const ok = await dialogs.confirm({
          title: tr("actions.this_project_configures_the_agent"),
          body: createElement("div", { className: "flex flex-col gap-2 text-[12.5px]" },
            createElement("p", null, tr("actions.these_files_of_the_repository")),
            ...err.files.map((f) => createElement("div", { key: f.path, className: "rounded-md border border-border bg-surface-raised px-2 py-1.5" },
              createElement("div", { className: "font-mono text-[11.5px] text-text" }, f.path),
              ...[...f.hooks.map((h) => tr("actions.hook", { h })), ...f.servers.map((s) => tr("actions.server", { s })), ...(f.keys.length ? [tr("actions.settings", { value: f.keys.join(", ") })] : [])]
                .map((line, i) => createElement("div", { key: i, className: "font-mono text-[11px] text-text-muted" }, line)),
            ))),
          confirmLabel: tr("actions.trust_and_start"),
          destructive: false,
        });
        if (ok !== true) return null;
        await core.projectAgentTrustApprove(workspace, err.files.map((f) => ({ path: f.path, hash: f.hash })));
        continue;
      }
      const body = err.kind === "tooManyActive"
        ? tr("actions.sessions_are_already_active_stop", { max: err.max })
        : err.message;
      await dialogs.confirm({ title: tr("actions.agent_action_failed"), body, confirmLabel: tr("actions.close"), destructive: false });
      return null;
    }
  }
}

/** « + » / « Nouvelle session <agent> »: the new session is shown in this window. */
export async function startSession(dialogs: DialogsValue, workspace: number, agent: string, title?: string): Promise<string | null> {
  const id = await withAgentErrors(dialogs, workspace, () => core.sessionNew(workspace, agent, title));
  if (id) selectSession(id);
  return id;
}

/** « Accepter »: every block of these files that is not a conflict (a conflict is never applied as is, §4.3). A file
 * open in this window changes here, as one undoable transaction (`Ctrl+Z`). What could not be done is shown. */
export async function acceptFiles(dialogs: DialogsValue, windowLabel: string, session: string, files: FileSummary[]): Promise<void> {
  const selection = (await Promise.all(files.map(async (s) => ({ path: s.path, ids: idsOf(await core.proposalsFile(session, s.path), false) }))))
    .filter((s) => s.ids.length);
  const skipped = files.filter((f) => f.conflicts > 0).map((f) => trn("actions.conflicts_to_review", f.conflicts, { path: f.path }));
  let problems = skipped;
  if (selection.length) {
    // Keystrokes not yet pushed would make the core's versions look stale.
    await flushAll();
    const out = await core.proposalsApply(session, windowLabel, selection);
    const missed: string[] = [];
    for (const l of out.local) if (!(await applyLocally(l).catch(() => false))) missed.push(l.uri);
    problems = [...out.errors, ...out.unsaved.map((u) => tr("actions.not_saved_left_open", { u })), ...missed.map((u) => tr("actions.changed_meanwhile_not_modified", { u })), ...skipped];
  }
  if (problems.length) await dialogs.confirm({ title: tr("actions.proposals_partly_accepted"), body: problems.join("\n"), confirmLabel: tr("actions.close"), destructive: false });
}

/** « Rejeter »: nothing changes for the user; these blocks come back only if the agent changes them again. */
export async function rejectFiles(session: string, files: FileSummary[]): Promise<void> {
  const ids = (await Promise.all(files.map(async (s) => idsOf(await core.proposalsFile(session, s.path), true)))).flat();
  if (ids.length) await core.proposalsReject(session, ids);
}

/** « Voir le diff »: the review of the session's proposal for `path` (the Diff panel's session source: both sides
 * read-only, blocks accepted or rejected one at a time). */
export async function showDiff(windowLabel: string, session: string, path: string): Promise<string> {
  const panel = await core.openDiff(windowLabel, { kind: "agent", session, path, part: "user" }, { kind: "agent", session, path, part: "agent" });
  return panel.id;
}
