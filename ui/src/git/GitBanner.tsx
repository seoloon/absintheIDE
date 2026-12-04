import { useEffect, useState } from "react";
import { Button } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { selectOutput } from "../lsp/ServerStatus";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { dismissFailure, GIT_OUTPUT, opOf, useGit, waitOp, type GitError, type GitOp, type GitStatus } from "./gitStore";

const STATE: Record<string, string> = { merging: "Fusion en cours", cherryPicking: "Cherry-pick en cours", reverting: "Annulation de commit en cours", bisecting: "Bisect en cours" };

/** What the failure says, in a line (git's own words stay in « Sortie › Git »). */
function message(e: GitError): string {
  switch (e.kind) {
    case "authRequired": return "Git demande des identifiants qu’aucun gestionnaire n’a fournis.";
    case "diverged": return "La branche locale et la distante ont divergé : fusionner ou rebaser ?";
    case "noUpstream": return "La branche n’a pas encore de branche distante.";
    case "rejected": return "Push refusé : la branche distante a des commits que vous n’avez pas.";
    case "locked": return "Une autre opération Git est en cours dans ce dépôt (index.lock).";
    case "conflict": return "Conflits : résolvez-les, puis Continuer.";
    case "notARepo": return "Ce dossier n’est pas dans un dépôt Git.";
    case "missing": return "Git est introuvable.";
    case "failed": return (e.stderr.trim().split("\n").find((l) => l.trim()) ?? `${e.command} a échoué (code ${e.code})`).trim();
    case "cancelled": return "Annulé.";
  }
}

/** A banner of the panel (narrow: the message above its buttons). */
function Banner({ tone, message, children }: { tone: "warning" | "error"; message: React.ReactNode; children?: React.ReactNode }) {
  const colors = tone === "error" ? "border-danger/45 bg-danger-muted" : "border-accent-2/45 bg-accent-2-muted";
  return (
    <div role={tone === "error" ? "alert" : "status"} className={`mx-3 mb-2 flex flex-col gap-2 rounded-lg border px-2.5 py-2 text-[12px] ${colors}`}>
      <div className={tone === "error" ? "text-danger" : "text-accent-2"}>{message}</div>
      {children && <div className="flex flex-wrap gap-1.5">{children}</div>}
    </div>
  );
}

/** The repository's state (merge, rebase n/m, cherry-pick: Continuer / Abandonner / Passer) and the last write that
 * failed, with what fixes it (conception §2.4–2.6). */
export function GitBanner({ status }: { status: GitStatus }) {
  const { windowLabel, showPanel } = useWorkbench();
  const { failure } = useGit();
  const run = useRunOp();
  const fail = useFail();
  const conflicts = status.entries.filter((e) => e.conflict).length;
  const op: GitOp | undefined = failure ? opOf(failure.id) : undefined;
  // « Réessayer dans un terminal » shows the command it types.
  const [command, setCommand] = useState<string | null>(null);
  useEffect(() => {
    const e = failure?.error;
    // Another window's write: the command the error carries (redacted by the core).
    setCommand(e?.kind === "authRequired" && !op ? e.command : null);
    if (e?.kind === "authRequired" && op) void core.gitCommandLine(windowLabel, op).then(setCommand, () => {});
  }, [failure, op, windowLabel]);

  const output = () => { selectOutput(GIT_OUTPUT); showPanel("output"); };
  const pullThenPush = async (strategy: "merge" | "rebase" | null) => {
    const id = await run({ kind: "pull", remote: null, strategy });
    if (id !== null && (await waitOp(id)) === null && op?.kind === "push") await run(op);
  };
  const sm = (label: string, onClick: () => void) => <Button size="sm" variant="secondary" onClick={onClick}>{label}</Button>;

  const st = status.state;
  const stateLine = st.kind === "clean" ? null : `${st.kind === "rebasing" ? `Rebase en cours${st.total ? ` (${st.step}/${st.total})` : ""}` : STATE[st.kind]}${conflicts ? ` : ${conflicts} conflit${conflicts > 1 ? "s" : ""}` : ""}`;

  let action: React.ReactNode = null;
  if (failure) {
    const e = failure.error;
    if (e.kind === "authRequired" && op) action = sm("Réessayer dans un terminal", () => void core.gitRetryInTerminal(windowLabel, op).then(dismissFailure, fail));
    else if (e.kind === "diverged") action = <>{sm("Fusionner", () => void run({ kind: "pull", remote: null, strategy: "merge" }))}{sm("Rebaser", () => void run({ kind: "pull", remote: null, strategy: "rebase" }))}</>;
    else if (e.kind === "noUpstream") action = sm("Publier la branche", () => void run({ kind: "push", remote: op?.kind === "push" ? op.remote : null, setUpstream: true, forceWithLease: false }));
    else if (e.kind === "rejected" && op?.kind === "push") action = sm("Pull puis push", () => void pullThenPush(null));
  }

  // Conflicts are the state banner's.
  const shown = failure && !(failure.error.kind === "conflict" && stateLine) ? failure : null;
  return (
    <>
      {stateLine && (st.kind === "bisecting" ? (
        // No write of the panel ends a bisect (`git bisect reset`, in a terminal).
        <Banner tone="warning" message={<>{stateLine}. Terminez-le dans un terminal : <code className="font-mono">git bisect reset</code></>} />
      ) : (
        <Banner tone="warning" message={stateLine}>
          {sm("Continuer", () => void run({ kind: "continue" }))}
          {sm("Abandonner", () => void run({ kind: "abort" }))}
          {/* `--skip`: rebase, cherry-pick and revert (not merge). */}
          {st.kind !== "merging" && sm("Passer", () => void run({ kind: "skip" }))}
        </Banner>
      ))}
      {shown && (
        <Banner
          tone={shown.error.kind === "diverged" || shown.error.kind === "noUpstream" ? "warning" : "error"}
          message={
            <span className="flex flex-col gap-1">
              <span>{message(shown.error)}</span>
              {command && <code className="selectable break-all font-mono text-[11.5px] text-text-muted">{command}</code>}
            </span>
          }
        >
          {action}
          {sm("Sortie Git", output)}
          {sm("Fermer", dismissFailure)}
        </Banner>
      )}
    </>
  );
}
