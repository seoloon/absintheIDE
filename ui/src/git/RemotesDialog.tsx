import { useEffect, useState } from "react";
import { Button, Modal, useDialogs } from "@coresys/cscl-ui";
import { core, type GitRemote } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { useGit } from "./gitStore";

const action = "rounded-md px-1.5 py-0.5 text-[12px] text-text-muted hover:bg-surface-hover hover:text-text disabled:opacity-50";

/** « Remotes… »: each remote with its URLs (never a password), Fetch, Renommer, Changer l'URL, Supprimer (confirmed,
 * naming what is forgotten); « Ajouter un remote ». */
export function RemotesDialog({ onClose }: { onClose: () => void }) {
  const { windowLabel } = useWorkbench();
  const { done, running } = useGit();
  const dialogs = useDialogs();
  const run = useRunOp();
  const [remotes, setRemotes] = useState<GitRemote[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Read again when a write ends (an added, renamed or removed remote).
  useEffect(() => void core.gitRemotes(windowLabel).then(setRemotes, (e) => setError(String(e))), [done, windowLabel]);

  const add = async () => {
    const name = await dialogs.prompt({ title: "Ajouter un remote", label: "Nom", initialValue: remotes?.length ? "" : "origin", confirmLabel: "Suivant" });
    const url = name && (await dialogs.prompt({ title: `URL de ${name}`, label: "URL", confirmLabel: "Ajouter" }));
    if (name && url) void run({ kind: "addRemote", name, url });
  };
  const rename = async (r: GitRemote) => {
    const to = await dialogs.prompt({ title: `Renommer le remote « ${r.name} »`, label: "Nouveau nom", initialValue: r.name, confirmLabel: "Renommer" });
    if (to && to !== r.name) void run({ kind: "renameRemote", from: r.name, to });
  };
  const setUrl = async (r: GitRemote) => {
    // The URL shown has no password: one kept in the old URL is not carried over.
    const url = await dialogs.prompt({ title: `URL de « ${r.name} »`, label: "URL", initialValue: r.fetchUrl, confirmLabel: "Changer l’URL" });
    if (url && url !== r.fetchUrl) void run({ kind: "setRemoteUrl", name: r.name, url });
  };

  return (
    <Modal onClose={onClose} labelledBy="remotes-title">
      <div className="flex max-h-[80vh] w-[560px] max-w-full flex-col gap-3 p-6">
        <h1 id="remotes-title" className="text-base font-semibold">Remotes</h1>
        <div className="min-h-0 flex-1 overflow-auto">
          {error && <p className="selectable text-[12px] text-danger">{error}</p>}
          {remotes?.length === 0 && <p className="text-[12.5px] text-text-muted">Aucun remote.</p>}
          {remotes?.map((r) => (
            <div key={r.name} className="flex flex-col gap-1 border-b border-border py-2.5 last:border-b-0">
              <div className="flex items-center gap-2">
                <span className="text-[13px] font-medium">{r.name}</span>
                <span className="flex-1" />
                <button type="button" className={action} disabled={running > 0} onClick={() => void run({ kind: "fetch", remote: r.name, prune: false })}>Fetch</button>
                <button type="button" className={action} onClick={() => void rename(r)}>Renommer…</button>
                <button type="button" className={action} onClick={() => void setUrl(r)}>Changer l’URL…</button>
                <button type="button" className={`${action} hover:text-danger`} onClick={() => void run({ kind: "removeRemote", name: r.name })}>Supprimer…</button>
              </div>
              <span className="selectable break-all font-mono text-[11.5px] text-text-muted">{r.fetchUrl}</span>
              {r.pushUrl && r.pushUrl !== r.fetchUrl && <span className="selectable break-all font-mono text-[11.5px] text-text-muted">push : {r.pushUrl}</span>}
            </div>
          ))}
        </div>
        <div className="flex justify-between gap-2">
          <Button variant="secondary" onClick={() => void add()}>Ajouter un remote…</Button>
          <Button variant="secondary" onClick={onClose}>Fermer</Button>
        </div>
      </div>
    </Modal>
  );
}
