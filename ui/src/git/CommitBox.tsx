import { useEffect, useMemo, useRef, useState } from "react";
import { Check, CircleAlert, Sparkles, TriangleAlert } from "lucide-react";
import { useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { askCommitMessage, useCommitProposal } from "../agents/commitMessage";
import { Tooltip } from "../lib/Tooltip";
import { textMenu } from "../lib/textMenu";
import { useFail } from "../lib/clipboard";
import { isMac, matchShortcut } from "../workbench/keymap";
import { useShortcutLabel } from "../workbench/shortcuts";
import { settings } from "../lib/settings";
import { useRunOp } from "./confirmLoss";
import { waitOp } from "./gitStore";
import { useWorkbench } from "../workbench/context";
import { diagnosticsStore, useDiagnosticsVersion } from "../lsp/clients";
import { countProblems } from "../lsp/problems";
import { tr, trn } from "../lib/i18n.ts";

/** The subject line git tools show whole (jet-01: the first line past 72 characters is pointed out). */
const SUBJECT = 72;
// jet-01 fits « Commit (2 fichiers) » and « Commit et push » side by side in the 300 px column: tight padding and tracking.
const button = "flex h-8 items-center justify-center gap-1 rounded-lg px-2 text-[12px] font-medium tracking-[-0.01em] whitespace-nowrap disabled:opacity-50";

/** The « Amend » checkbox: in the commit buttons' menu (right click) and the panel's « … » menu. */
export const amendEntry = (amend: boolean, setAmend: (a: boolean) => void): MenuEntry =>
  ({ type: "checkbox-item", key: "amend", label: tr("commitBox.amend_change_the_last_commit"), checked: amend, onSelect: () => setAmend(!amend) });

/** « Message du commit » (`Ctrl+Entrée` commits), « Commit (n fichiers) » (« Amend » in its menu), « Commit et push ». */
export function CommitBox({ staged, amend, setAmend, busy }: { staged: number; amend: boolean; setAmend: (a: boolean) => void; busy: boolean }) {
  const [message, setMessage] = useState("");
  const amendItem = amendEntry(amend, setAmend);
  const run = useRunOp();
  const label = useShortcutLabel();
  const menu = useContextMenu();
  const fail = useFail();
  const dialogs = useDialogs();
  const proposal = useCommitProposal();
  const taken = useRef(proposal?.n ?? 0);
  // The agent's answer, used as the message (the user commits it, or edits it first).
  useEffect(() => { if (proposal && proposal.n !== taken.current) { taken.current = proposal.n; setMessage(proposal.text); } }, [proposal]);
  const subject = message.split("\n")[0].length;
  // The project's problems (« Problèmes »): warnings only point it out, errors hold the commit until « Commiter quand même ».
  const { windowLabel, workspace, showPanel } = useWorkbench();
  const v = useDiagnosticsVersion(windowLabel);
  const { error: errors, warning: warnings } = useMemo(() => countProblems(diagnosticsStore, workspace.root), [v, workspace.root]);
  const [forced, setForced] = useState(false);
  const held = errors > 0 && !forced;
  const can = message.trim() !== "" && (staged > 0 || amend) && !busy && !held;

  const commit = async (push: boolean) => {
    if (!can) return;
    const id = await run({ kind: "commit", message, amend, signOff: false });
    if (id === null) return;
    const error = await waitOp(id);
    if (error) return;
    setMessage("");
    setAmend(false);
    setForced(false);
    // An amended commit already pushed replaces the remote one: only with --force-with-lease, confirmed.
    if (push) void run({ kind: "push", remote: null, setUpstream: false, forceWithLease: amend || settings().gitForceWithLease });
  };

  return (
    <div className="flex flex-col gap-2">
      <label htmlFor="git-commit-message" className="mt-1.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        {tr("commitBox.commit_message")}{amend && <span className="ml-1.5 normal-case tracking-normal text-accent-2">{tr("commitBox.changes_the_last_commit")}</span>}
      </label>
      <textarea
        id="git-commit-message"
        rows={3}
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        onKeyDown={(e) => {
          if (matchShortcut(e, isMac, "editor") === "commit") { e.preventDefault(); void commit(false); }
        }}
        onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, textMenu(e.currentTarget, fail)); }}
        placeholder={tr("commitBox.message_to_commit", { value: label("commit") })}
        className="resize-none rounded-lg border border-border bg-surface-raised px-2.5 py-2 text-[12.5px] leading-[1.26] text-text outline-none placeholder:text-text-muted focus:border-accent"
      />
      <button type="button" disabled={staged === 0} onClick={() => void askCommitMessage(dialogs, windowLabel, workspace, () => showPanel("agentConversation")).catch(fail)} className="-mt-0.5 flex items-center gap-1.5 self-start text-[11.5px] text-text-muted underline-offset-2 hover:text-text hover:underline disabled:opacity-50">
        <Sparkles size={13} strokeWidth={1.75} className="shrink-0" />{tr("commitBox.write_the_message_with_an")}
      </button>
      {subject > SUBJECT && <span className="-mt-1 text-[11px] text-accent-2">{tr("commitBox.first_line")}{" "}{subject}{" "}{tr("commitBox.characters")}{SUBJECT}{" "}{tr("commitBox.advised")}</span>}
      {errors > 0 ? (
        <div className="-mt-0.5 flex items-start gap-1.5 text-[11px] text-danger">
          <CircleAlert size={13} strokeWidth={1.75} className="mt-px shrink-0" />
          <span className="flex-1">
            <button type="button" onClick={() => showPanel("problems")} className="underline-offset-2 hover:underline">{trn("count.error_in_project", errors)}</button>
            {forced ? tr("commitBox.commit_allowed_anyway") : tr("commitBox.commit_blocked")}
            {!forced && <button type="button" onClick={() => setForced(true)} className="font-medium underline underline-offset-2">{tr("commitBox.commit_anyway")}</button>}
          </span>
        </div>
      ) : warnings > 0 && (
        <button type="button" onClick={() => showPanel("problems")} className="-mt-0.5 flex items-center gap-1.5 self-start text-[11px] text-accent-2 underline-offset-2 hover:underline">
          <TriangleAlert size={13} strokeWidth={1.75} className="shrink-0" />{trn("count.warning_in_project", warnings)}
        </button>
      )}
      <div className="flex gap-1.5" onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, [amendItem]); }}>
        <Tooltip label={amend ? tr("commitBox.change_the_last_commit_amend") : tr("commitBox.commit_staged_files")} shortcut={label("commit")}>
          <button type="button" disabled={!can} onClick={() => void commit(false)} className={`${button} min-w-0 flex-1 bg-accent text-bg`}>
            <Check size={14} strokeWidth={1.75} className="shrink-0" /><span className="truncate">{amend ? "Amend" : "Commit"} ({trn("count.file", staged)})</span>
          </button>
        </Tooltip>
        <button type="button" disabled={!can} onClick={() => void commit(true)} className={`${button} min-w-0 shrink border border-border bg-surface-raised text-text hover:bg-surface-hover`}>
          <span className="truncate">{tr("commitBox.commit_and_push")}</span>
        </button>
      </div>
      {menu.element}
    </div>
  );
}
