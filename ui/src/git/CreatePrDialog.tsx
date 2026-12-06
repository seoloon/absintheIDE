import { useState } from "react";
import { AppModal } from "../lib/AppModal";
import { LoaderCircle } from "lucide-react";
import { Button, Switch, TextArea, TextField } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { prCreateCommand } from "./history";

/** « Créer une pull request »: title, description, base branch, draft; the exact `gh pr create` command is shown before
 * it runs (the description goes to its input). `onCreated`: the new pull request's URL. */
export function CreatePrDialog({ branch, defaultTitle, defaultBase, onClose, onCreated }: {
  branch: string; defaultTitle: string; defaultBase: string; onClose: () => void; onCreated: (url: string) => void;
}) {
  const { windowLabel } = useWorkbench();
  const [title, setTitle] = useState(defaultTitle);
  const [body, setBody] = useState("");
  const [base, setBase] = useState(defaultBase);
  const [draft, setDraft] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ready = title.trim() !== "" && base.trim() !== "" && !busy;
  const create = () => {
    if (!ready) return;
    setBusy(true);
    setError(null);
    core.gitPrCreate(windowLabel, title, body, base, draft).then(onCreated, (e) => { setError(String(e)); setBusy(false); });
  };
  return (
    <AppModal onClose={() => !busy && onClose()} labelledBy="create-pr-title">
      <form className="flex w-[520px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); create(); }}>
        <h1 id="create-pr-title" className="text-base font-semibold">Créer une pull request</h1>
        <p className="text-[12.5px] text-text-muted">Depuis <span className="font-mono">{branch}</span>, par GitHub CLI (gh) et sa propre connexion.</p>
        <TextField label="Titre" value={title} onChange={(e) => setTitle(e.target.value)} autoFocus />
        <TextArea label="Description" rows={6} value={body} onChange={(e) => setBody(e.target.value)} />
        <div className="flex items-end gap-4">
          <TextField label="Branche de base" mono value={base} onChange={(e) => setBase(e.target.value)} className="flex-1" />
          <div className="flex h-9 items-center gap-2 text-[12.5px]">
            <Switch label="Brouillon" checked={draft} onChange={setDraft} />
            <span aria-hidden="true" onClick={() => setDraft(!draft)} className="cursor-default">Brouillon</span>
          </div>
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[12px] text-text-muted">Commande exécutée (la description passe par son entrée) :</span>
          <code className="selectable break-all rounded-md bg-surface-raised px-2 py-1 font-mono text-[12px]">{prCreateCommand(title, base, draft)}</code>
        </div>
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>Annuler</Button>
          <Button type="submit" disabled={!ready}>{busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}Créer la pull request</Button>
        </div>
      </form>
    </AppModal>
  );
}
