// « Rédiger le message avec un agent »: the staged patch goes to a session; its answer is offered as the commit message
// (« Utiliser comme message du commit »), written in the Git panel's field. Nothing is committed.
import { useSyncExternalStore } from "react";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { sendToAgent } from "./fixActions";
import { cleanMessage } from "./commitMessage.pure";

const asked = new Set<string>();
let proposal: { text: string; n: number } | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => (listeners.add(l), () => void listeners.delete(l));

export const PROMPT = "Rédige le message du commit pour les changements indexés ci-dessous : une première ligne de 72 caractères au plus à l’impératif, une ligne vide, puis si utile quelques lignes d’explication. Réponds avec le message seul, sans commentaire ni guillemets.";

export async function askCommitMessage(dialogs: DialogsValue, windowLabel: string, workspace: { id: number; root: string }, showPanel: () => void): Promise<void> {
  const diff = await core.gitStagedDiff(windowLabel);
  const id = await sendToAgent(dialogs, workspace, [{ type: "text", text: `${PROMPT}\n\n\`\`\`diff\n${diff}\n\`\`\`` }], showPanel, "Message du commit");
  if (id) { asked.add(id); emit(); }
}

/** Whether `session` was asked for a commit message (its last answer then gets the button). */
export const hasAskedCommit = (session: string) => asked.has(session);
export const useCommitAsked = (session: string) => useSyncExternalStore(subscribe, () => asked.has(session));


export function setCommitProposal(text: string) {
  proposal = { text: cleanMessage(text), n: (proposal?.n ?? 0) + 1 };
  emit();
}
export const useCommitProposal = () => useSyncExternalStore(subscribe, () => proposal);
