// What the agent panels do through the core (conception phase 4 §4.4, §6, §8): start a session, send a message, accept
// or reject proposals. Session errors that ask the user something first (`agentConfig`, `tooManyActive`) are asked
// here, then the action is tried again.
import { createElement } from "react";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core, type AgentsError, type ProposalFile } from "../lib/core";
import { applyLocally } from "../lsp/applyEdit";
import { flushAll } from "../editor/collab";
import { selectSession, type FileSummary } from "./agentsStore";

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
          title: "Ce projet configure l’agent",
          body: createElement("div", { className: "flex flex-col gap-2 text-[12.5px]" },
            createElement("p", null, "Ces fichiers du dépôt règlent l’agent (commandes lancées, serveurs, autorisations). Lisez-les avant de démarrer :"),
            ...err.files.map((f) => createElement("div", { key: f.path, className: "rounded-md border border-border bg-surface-raised px-2 py-1.5" },
              createElement("div", { className: "font-mono text-[11.5px] text-text" }, f.path),
              ...[...f.hooks.map((h) => `commande : ${h}`), ...f.servers.map((s) => `serveur : ${s}`), ...(f.keys.length ? [`réglages : ${f.keys.join(", ")}`] : [])]
                .map((line, i) => createElement("div", { key: i, className: "font-mono text-[11px] text-text-muted" }, line)),
            ))),
          confirmLabel: "Faire confiance et démarrer",
          destructive: false,
        });
        if (ok !== true) return null;
        await core.projectAgentTrustApprove(workspace, err.files.map((f) => ({ path: f.path, hash: f.hash })));
        continue;
      }
      const body = err.kind === "tooManyActive"
        ? `${err.max} sessions sont déjà actives. Arrêtez-en une (menu de son onglet, « Arrêter ») puis réessayez.`
        : err.message;
      await dialogs.confirm({ title: "Action de l’agent impossible", body, confirmLabel: "Fermer", destructive: false });
      return null;
    }
  }
}

/** « + » / « Nouvelle session <agent> »: the new session is shown in this window. */
export async function startSession(dialogs: DialogsValue, workspace: number, agent: string): Promise<string | null> {
  const id = await withAgentErrors(dialogs, workspace, () => core.sessionNew(workspace, agent));
  if (id) selectSession(id);
  return id;
}

/** The ids `proposals_apply` / `proposals_reject` take for a file: a text's blocks (`conflicts` too, or not), a whole
 * file's id. */
function idsOf(f: ProposalFile, conflicts: boolean): string[] {
  const p = f.proposal;
  if (!p) return [];
  if (p.kind === "text") return p.hunks.filter((h) => conflicts || !h.conflict).map((h) => h.id);
  if (p.kind === "binary" && p.conflict && !conflicts) return [];
  return [p.id];
}

/** « Accepter »: every block of these files that is not a conflict (a conflict is never applied as is, §4.3). A file
 * open in this window changes here, as one undoable transaction (`Ctrl+Z`). What could not be done is shown. */
export async function acceptFiles(dialogs: DialogsValue, windowLabel: string, session: string, files: FileSummary[]): Promise<void> {
  const selection = (await Promise.all(files.map(async (s) => ({ path: s.path, ids: idsOf(await core.proposalsFile(session, s.path), false) }))))
    .filter((s) => s.ids.length);
  const skipped = files.filter((f) => f.conflicts > 0).map((f) => `${f.path} : ${f.conflicts} conflit${f.conflicts > 1 ? "s" : ""}, à relire dans le diff`);
  let problems = skipped;
  if (selection.length) {
    // Keystrokes not yet pushed would make the core's versions look stale.
    await flushAll();
    const out = await core.proposalsApply(session, windowLabel, selection);
    const missed: string[] = [];
    for (const l of out.local) if (!(await applyLocally(l).catch(() => false))) missed.push(l.uri);
    problems = [...out.errors, ...out.unsaved.map((u) => `non enregistré, laissé ouvert : ${u}`), ...missed.map((u) => `changé entre-temps, non modifié : ${u}`), ...skipped];
  }
  if (problems.length) await dialogs.confirm({ title: "Propositions acceptées en partie", body: problems.join("\n"), confirmLabel: "Fermer", destructive: false });
}

/** « Rejeter »: nothing changes for the user; these blocks come back only if the agent changes them again. */
export async function rejectFiles(session: string, files: FileSummary[]): Promise<void> {
  const ids = (await Promise.all(files.map(async (s) => idsOf(await core.proposalsFile(session, s.path), true)))).flat();
  if (ids.length) await core.proposalsReject(session, ids);
}

/** « Voir le diff »: the user's text against the agent's, side by side (read-only texts; the live review is the
 * Diff panel's session source). */
export async function showDiff(windowLabel: string, session: string, path: string): Promise<string> {
  const f = await core.proposalsFile(session, path);
  const panel = await core.openDiff(windowLabel,
    { kind: "text", label: `${path} (copie de travail)`, text: f.user ?? "" },
    { kind: "text", label: `${path} (proposition de l’agent)`, text: f.agent ?? "" });
  return panel.id;
}
