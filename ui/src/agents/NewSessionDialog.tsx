import { useEffect, useState } from "react";
import { AppModal } from "../lib/AppModal";
import { invoke } from "@tauri-apps/api/core";
import { Button, TextField, useDialogs } from "@coresys/cscl-ui";
import { AgentBadge } from "./AgentBadge";
import { startSession } from "./actions";
import { agentName, useAgentSpecs } from "./agentsStore";

type Detected = [id: string, detection: { state: string }, latest: string | null];

/** « Nouvelle session »: the agent (the ones found on the machine first; an absent one cannot start — installing is
 * Réglages › Agents), an optional title. The permission mode is chosen in the session's settings: the agent announces
 * its modes once it runs. A project that configures the agent asks its confirmation when the session starts
 * (`withAgentErrors`). */
export function NewSessionDialog({ workspace, onClose, onStarted }: { workspace: number; onClose: () => void; onStarted: (id: string) => void }) {
  const dialogs = useDialogs();
  const specs = useAgentSpecs();
  const [detected, setDetected] = useState<Detected[] | null>(null);
  const [agent, setAgent] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => void invoke<Detected[]>("agents_detect").then(setDetected, () => setDetected([])), []);
  const state = (id: string) => detected?.find(([d]) => d === id)?.[1].state ?? "missing";
  const usable = (id: string) => state(id) === "installed" || state(id) === "needsAuth";
  const ordered = [...specs].sort((a, b) => Number(usable(b.id)) - Number(usable(a.id)));
  const chosen = agent ?? ordered.find((s) => usable(s.id))?.id ?? null;
  const start = async () => {
    if (!chosen) return;
    setBusy(true);
    const id = await startSession(dialogs, workspace, chosen, title.trim() || undefined);
    setBusy(false);
    if (id) { onStarted(id); onClose(); }
  };
  return (
    <AppModal onClose={onClose} labelledBy="new-session-title">
      <form className="flex w-[420px] max-w-full flex-col gap-4 p-6" onSubmit={(e) => { e.preventDefault(); void start(); }}>
        <h1 id="new-session-title" className="text-base font-semibold">Nouvelle session</h1>
        <div role="radiogroup" aria-label="Agent" className="flex flex-col gap-1.5">
          {detected === null && <span className="text-xs text-text-muted">Recherche des agents…</span>}
          {detected !== null && ordered.map((s) => (
            <button
              key={s.id} type="button" role="radio" aria-checked={chosen === s.id} disabled={!usable(s.id)} onClick={() => setAgent(s.id)}
              className={`flex items-center gap-3 rounded-lg border px-3 py-2 text-left disabled:opacity-50 ${chosen === s.id ? "border-accent bg-accent-muted" : "border-border hover:bg-surface-hover"}`}
            >
              <AgentBadge agent={s.id} />
              <span className="flex-1 text-[13px]">{agentName(s.id)}</span>
              <span className="text-xs text-text-muted">{usable(s.id) ? (state(s.id) === "needsAuth" ? "non connecté" : "installé") : "absent"}</span>
            </button>
          ))}
        </div>
        <TextField aria-label="Titre (facultatif)" placeholder="Titre (facultatif)" value={title} onChange={(e) => setTitle(e.target.value)} />
        <div className="flex justify-end gap-2">
          <Button type="button" variant="secondary" onClick={onClose}>Annuler</Button>
          <Button type="submit" disabled={!chosen || busy}>Démarrer</Button>
        </div>
      </form>
    </AppModal>
  );
}
