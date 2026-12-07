// « Corriger avec l'agent »: sends diagnostics to the project's ready session (else starts one with the first agent
// that is installed), and shows the conversation.
import { invoke } from "@tauri-apps/api/core";
import type { DialogsValue } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { settings } from "../lib/settings";
import type { ContentBlock } from "./conversation";
import type { LocatedDiagnostic } from "../lsp/diagnosticText";
import { agentsState, shownSession, selectSession } from "./agentsStore";
import { startSession } from "./actions";
import { buildFixPrompt, targetSession } from "./fixWithAgent";
import { tr } from "../lib/i18n.ts";

type Detected = [string, { state: string }];

export async function fixWithAgent(
  dialogs: DialogsValue, windowLabel: string, workspace: { id: number; root: string }, diagnostics: LocatedDiagnostic[], showPanel: () => void,
): Promise<void> {
  if (!diagnostics.length) return;
  const contents = new Map<string, string[]>();
  for (const path of new Set(diagnostics.map((d) => d.path))) {
    const t = await core.fileTextAt(windowLabel, path).catch(() => null);
    contents.set(path, (t?.text ?? "").split(/\r?\n/));
  }
  await sendToAgent(dialogs, workspace, buildFixPrompt(diagnostics, workspace.root, (p) => contents.get(p) ?? []), showPanel, tr("fixActions.fixes"));
}

/** `prompt` to the project's ready session, else to a new one (`title`) with the first installed agent; the conversation
 * is shown. Used by « Corriger avec l'agent » and the palette's « Demander à… ». */
export async function sendToAgent(dialogs: DialogsValue, workspace: { id: number; root: string }, prompt: ContentBlock[], showPanel: () => void, title: string): Promise<string | null> {
  let session = targetSession(agentsState().sessions, workspace.root, shownSession()?.id)?.id ?? null;
  if (!session) {
    const detected = await invoke<Detected[]>("agents_detect").catch(() => [] as Detected[]);
    const ready = ([, d]: Detected) => d.state === "installed" || d.state === "needsAuth";
    const wanted = settings().defaultAgent;
    const agent = (detected.find((d) => d[0] === wanted && ready(d)) ?? detected.find(ready))?.[0];
    if (!agent) {
      await dialogs.confirm({ title: tr("fixActions.no_agent_installed"), body: tr("fixActions.install_an_agent_agents_panel"), confirmLabel: tr("fixActions.close"), destructive: false });
      return null;
    }
    session = await startSession(dialogs, workspace.id, agent, title);
    if (!session) return null;
  }
  selectSession(session);
  showPanel();
  await waitReady(session);
  await core.sessionPrompt(session, prompt);
  return session;
}

/** A session just started is not ready at once: waits for it (30 s at most); throws if it never is. */
export async function waitReady(session: string): Promise<void> {
  for (let i = 0; i < 300; i++) {
    const s = agentsState().all.find((x) => x.id === session);
    if (!s || s.state.state === "ready") break;
    if (s.state.state === "error" || s.state.state === "finished") throw new Error(tr("fixActions.the_session_did_not_start"));
    await new Promise((r) => setTimeout(r, 100));
  }
  if (agentsState().all.find((x) => x.id === session)?.state.state !== "ready") throw new Error(tr("fixActions.the_session_is_not_ready"));
}
