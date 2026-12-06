import { useState } from "react";
import { Shield } from "lucide-react";
import { core, type PermissionAnswer } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { baseName } from "../lib/paths";
import { agentName, type PendingPermission, type SessionInfo } from "./agentsStore";
import { shownCommand } from "./conversation";

const button = "inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 text-[12px] font-medium disabled:cursor-not-allowed disabled:opacity-50";

/** What the agent wants to touch: its paths (locations, diffs, `rawInput`). */
function pathsOf(p: PendingPermission): string[] {
  const raw = p.toolCall.rawInput as Record<string, unknown> | undefined;
  const paths = [
    ...(p.toolCall.locations ?? []).map((l) => l.path),
    ...(p.toolCall.content ?? []).flatMap((c) => (c.type === "diff" ? [c.path] : [])),
    ...["file_path", "path", "notebook_path", "url"].flatMap((k) => (typeof raw?.[k] === "string" ? [raw[k] as string] : [])),
  ];
  return [...new Set(paths)];
}

/** « Claude Code veut exécuter une commande », « … veut modifier monitor.rs »: by the kind of the call. */
export function permissionTitle(agent: string, p: PendingPermission): string {
  const paths = pathsOf(p).map(baseName);
  const what = paths.length ? paths.join(", ") : p.toolCall.title ?? "";
  switch (p.toolCall.kind) {
    case "execute": return `${agent} veut exécuter une commande`;
    case "edit": return `${agent} veut modifier ${what}`;
    case "delete": return `${agent} veut supprimer ${what}`;
    case "move": return `${agent} veut déplacer ${what}`;
    case "read": return `${agent} veut lire ${what}`;
    case "fetch": return `${agent} veut accéder à ${what}`;
    default: return `${agent} demande : ${p.toolCall.title ?? "une action"}`;
  }
}

/** A permission the agent waits for (conception phase 4 §6), in every window of the project: the exact command (or
 * paths), the session copy it runs in, « Refuser / Toujours pour ce projet / Autoriser une fois ». No key answers it
 * (neither Entrée nor a letter): a click, or Tab then Entrée on the button. `allowOnce: false`: the agent offers no
 * one-time allow, only « Refuser » can be answered. The first answer from any window wins; the core then clears the
 * card everywhere. */
export function PermissionCard({ session, permission }: { session: SessionInfo; permission: PendingPermission }) {
  const fail = useFail();
  const [busy, setBusy] = useState(false);
  // A command the IDE cannot read is still shown (title, raw input), with a warning: never an allow asked blind.
  const command = permission.toolCall.kind === "execute" ? shownCommand(permission.toolCall.rawInput, permission.toolCall.title) : null;
  const detail = command?.text || pathsOf(permission).join("\n");
  const branch = session.copy.kind.type === "worktree" ? session.copy.kind.branch : null;
  const answer = (a: PermissionAnswer) => {
    setBusy(true);
    core.sessionAnswer(session.id, permission.request, a).catch((e) => {
      // Answered from another window meanwhile: the card goes with the core's next state.
      if (!String((e as { message?: string })?.message ?? e).includes("déjà reçu une réponse")) fail((e as { message?: string })?.message ?? e);
    }).finally(() => setBusy(false));
  };
  const allowTitle = permission.allowOnce ? undefined : "L’agent ne propose pas d’autorisation ponctuelle : seul « Refuser » peut lui être répondu.";
  return (
    <div role="group" aria-label="Demande d’autorisation" className="@container flex flex-col gap-2 rounded-[10px] border border-[color-mix(in_srgb,var(--color-accent-2)_40%,transparent)] bg-accent-2-muted px-3 py-2.5">
      <div className="flex items-start gap-2">
        <Shield size={16} strokeWidth={1.75} className="mt-0.5 shrink-0 text-accent-2" />
        <div className="flex min-w-0 flex-col gap-1">
          <span className="font-medium">{permissionTitle(agentName(session.agent), permission)}</span>
          {detail && <span className="whitespace-pre-wrap break-all font-mono text-[11.5px] text-text">{detail}</span>}
          {command && !command.read && <span className="text-[11.5px] text-text-muted">Commande non lue par l’IDE : vérifiez-la avant d’autoriser.</span>}
          <span className="text-[11.5px] text-text-muted">
            {branch ? <>Dans le worktree <span className="font-mono">{branch}</span></> : "Dans la copie de session"}
          </span>
        </div>
      </div>
      {/* Narrow panel: « Refuser » and « Toujours » side by side, « Autoriser une fois » on its own full-width row under
          them. The DOM order is the visual order in both layouts (Tab order). */}
      <div className="grid grid-cols-2 gap-1.5 @[22rem]:flex">
        <button type="button" disabled={busy} onClick={() => answer("reject")} className={`${button} justify-center text-text hover:bg-surface-hover`}>Refuser</button>
        <span className="hidden flex-1 @[22rem]:block" />
        <button
          type="button"
          disabled={busy || !permission.allowOnce || !permission.canAlways}
          title={allowTitle ?? (permission.canAlways ? undefined : "Commande composée ou plusieurs chemins : pas de règle possible, autorisez une fois.")}
          onClick={() => answer("alwaysForProject")}
          className={`${button} justify-center border border-border bg-surface-raised text-text hover:bg-surface-hover`}
        >
          Toujours pour ce projet
        </button>
        {/* Light theme: the mockup's darker amber (jet-01), white text readable on it. */}
        <button type="button" disabled={busy || !permission.allowOnce} title={allowTitle} onClick={() => answer("allowOnce")} className={`${button} col-span-2 justify-center bg-accent-2 text-bg [:root[data-theme=light]_&]:bg-[color-mix(in_srgb,var(--color-accent-2),black_17%)]`}>
          Autoriser une fois
        </button>
      </div>
    </div>
  );
}
