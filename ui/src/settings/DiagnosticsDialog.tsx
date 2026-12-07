import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";

type Entry = { name: string; size: number; preview: string };
const ISSUES = "https://github.com/seoloon/absintheIDE/issues/new";

/** Every file of the bundle, readable and removable, before anything is written. Nothing is sent. */
export function DiagnosticsDialog({ onClose }: { onClose: () => void }) {
  const [files, setFiles] = useState<Entry[] | null>(null);
  const [out, setOut] = useState<Set<string>>(new Set());
  const [shown, setShown] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [status, setStatus] = useState("");
  useEffect(() => void invoke<Entry[]>("diagnostics_prepare").then(setFiles, (e) => setStatus(String(e))), []);

  const write = async () => {
    try {
      const dest = await save({ defaultPath: `absinthe-diagnostic-${new Date().toISOString().slice(0, 10)}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
      if (!dest) return;
      await invoke("diagnostics_save", { names: files!.filter((f) => !out.has(f.name)).map((f) => f.name), note, dest });
      setStatus(`Enregistré : ${dest}`);
    } catch (e) {
      setStatus(String(e));
    }
  };
  const toggle = (name: string) => setOut((s) => { const n = new Set(s); if (!n.delete(name)) n.add(name); return n; });

  return (
    <AppModal onClose={onClose} labelledBy="diagnostics-title" className="w-[min(640px,92vw)] p-5">
      <div className="flex max-h-[70vh] flex-col gap-3 overflow-auto">
        <h2 id="diagnostics-title" className="text-[15px] font-semibold">Paquet de diagnostic</h2>
        <p className="text-xs text-text-muted">Les secrets et votre nom d’utilisateur sont masqués. Relisez avant de partager : rien n’est envoyé par Absinthe.</p>
        {!files && !status && <p className="text-xs text-text-muted">Préparation…</p>}
        {files?.map((f) => (
          <div key={f.name} className="flex flex-col gap-1">
            <div className="flex items-center gap-2 text-[13px]">
              <input type="checkbox" aria-label={`Inclure ${f.name}`} checked={!out.has(f.name)} onChange={() => toggle(f.name)} />
              <span className="min-w-0 flex-1 truncate">{f.name}</span>
              <span className="text-xs text-text-muted">{Math.ceil(f.size / 1000)} ko</span>
              <Button size="sm" variant="secondary" onClick={() => setShown(shown === f.name ? null : f.name)}>{shown === f.name ? "Masquer" : "Afficher"}</Button>
            </div>
            {shown === f.name && <pre className="selectable max-h-60 overflow-auto rounded-md border border-border p-2 text-[11px]">{f.preview}</pre>}
          </div>
        ))}
        <textarea className="min-h-16 rounded-md border border-border bg-transparent p-2 text-[13px]" aria-label="Description du problème" placeholder="Description du problème" value={note} onChange={(e) => setNote(e.target.value)} />
        {status && <p className="selectable text-xs text-text-muted">{status}</p>}
        <div className="flex justify-end gap-1.5">
          <Button size="sm" variant="secondary" onClick={() => void openUrl(ISSUES).catch((e) => setStatus(String(e)))}>Ouvrir un ticket</Button>
          <Button size="sm" disabled={!files} onClick={() => void write()}>Enregistrer le zip…</Button>
        </div>
      </div>
    </AppModal>
  );
}
