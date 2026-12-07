import { useEffect, useState } from "react";
import { Button } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { selectOutput } from "../lsp/ServerStatus";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { dismissFailure, GIT_OUTPUT, opOf, useGit, waitOp, type GitError, type GitOp, type GitStatus } from "./gitStore";
import { tr, trn } from "../lib/i18n.ts";

const STATE: Record<string, string> = { merging: tr("gitBanner.merge_in_progress"), cherryPicking: "Cherry-pick en cours", reverting: tr("gitBanner.revert_in_progress"), bisecting: tr("gitBanner.bisect_in_progress") };

/** What the failure says, in a line (git's own words stay in « Sortie › Git »). */
function message(e: GitError): string {
  switch (e.kind) {
    case "authRequired": return tr("gitBanner.git_asks_for_credentials_that");
    case "diverged": return tr("gitBanner.the_local_and_remote_branches");
    case "noUpstream": return tr("gitBanner.the_branch_has_no_remote");
    case "rejected": return tr("gitBanner.push_rejected_the_remote_branch");
    case "locked": return tr("gitBanner.another_git_operation_is_running");
    case "conflict": return tr("gitBanner.conflicts_resolve_them_then_continue");
    case "notARepo": return tr("gitBanner.this_folder_is_not_in");
    case "missing": return tr("gitBanner.git_was_not_found");
    case "failed": return (e.stderr.trim().split("\n").find((l) => l.trim()) ?? tr("gitBanner.failed_code", { command: e.command, code: e.code })).trim();
    case "cancelled": return tr("gitBanner.cancelled");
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
  const stateLine = st.kind === "clean" ? null : `${st.kind === "rebasing" ? tr("gitBanner.rebase_in_progress", { value: st.total ? ` (${st.step}/${st.total})` : "" }) : STATE[st.kind]}${conflicts ? tr("gitBanner.state_conflicts", { conflicts: trn("count.conflict", conflicts) }) : ""}`;

  let action: React.ReactNode = null;
  if (failure) {
    const e = failure.error;
    if (e.kind === "authRequired" && op) action = sm(tr("gitBanner.retry_in_a_terminal"), () => void core.gitRetryInTerminal(windowLabel, op).then(dismissFailure, fail));
    else if (e.kind === "diverged") action = <>{sm(tr("gitBanner.merge"), () => void run({ kind: "pull", remote: null, strategy: "merge" }))}{sm(tr("gitBanner.rebase"), () => void run({ kind: "pull", remote: null, strategy: "rebase" }))}</>;
    else if (e.kind === "noUpstream") action = sm(tr("gitBanner.publish_branch"), () => void run({ kind: "push", remote: op?.kind === "push" ? op.remote : null, setUpstream: true, forceWithLease: false }));
    else if (e.kind === "rejected" && op?.kind === "push") action = sm(tr("gitBanner.pull_then_push"), () => void pullThenPush(null));
  }

  // Conflicts are the state banner's.
  const shown = failure && !(failure.error.kind === "conflict" && stateLine) ? failure : null;
  return (
    <>
      {stateLine && (st.kind === "bisecting" ? (
        // No write of the panel ends a bisect (`git bisect reset`, in a terminal).
        <Banner tone="warning" message={<>{stateLine}{tr("gitBanner.finish_it_in_a_terminal")}{" "}<code className="font-mono">git bisect reset</code></>} />
      ) : (
        <Banner tone="warning" message={stateLine}>
          {sm(tr("gitBanner.continue"), () => void run({ kind: "continue" }))}
          {sm(tr("gitBanner.abort"), () => void run({ kind: "abort" }))}
          {/* `--skip`: rebase, cherry-pick and revert (not merge). */}
          {st.kind !== "merging" && sm(tr("gitBanner.skip"), () => void run({ kind: "skip" }))}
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
          {sm(tr("gitBanner.git_output"), output)}
          {sm(tr("gitBanner.close"), dismissFailure)}
        </Banner>
      )}
    </>
  );
}
