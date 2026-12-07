import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { tr } from "../lib/i18n.ts";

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
      setStatus(tr("diagnosticsDialog.saved", { dest }));
    } catch (e) {
      setStatus(String(e));
    }
  };
  const toggle = (name: string) => setOut((s) => { const n = new Set(s); if (!n.delete(name)) n.add(name); return n; });

  return (
    <AppModal onClose={onClose} labelledBy="diagnostics-title" className="w-[min(640px,92vw)] p-5">
      <div className="flex max-h-[70vh] flex-col gap-3 overflow-auto">
        <h2 id="diagnostics-title" className="text-[15px] font-semibold">{tr("diagnosticsDialog.diagnostic_bundle")}</h2>
        <p className="text-xs text-text-muted">{tr("diagnosticsDialog.secrets_and_your_user_name")}</p>
        {!files && !status && <p className="text-xs text-text-muted">{tr("diagnosticsDialog.preparing")}</p>}
        {files?.map((f) => (
          <div key={f.name} className="flex flex-col gap-1">
            <div className="flex items-center gap-2 text-[13px]">
              <input type="checkbox" aria-label={tr("diagnosticsDialog.include", { name: f.name })} checked={!out.has(f.name)} onChange={() => toggle(f.name)} />
              <span className="min-w-0 flex-1 truncate">{f.name}</span>
              <span className="text-xs text-text-muted">{Math.ceil(f.size / 1000)}{" "}{tr("diagnosticsDialog.kb")}</span>
              <Button size="sm" variant="secondary" onClick={() => setShown(shown === f.name ? null : f.name)}>{shown === f.name ? tr("diagnosticsDialog.hide") : tr("diagnosticsDialog.show")}</Button>
            </div>
            {shown === f.name && <pre className="selectable max-h-60 overflow-auto rounded-md border border-border p-2 text-[11px]">{f.preview}</pre>}
          </div>
        ))}
        <textarea className="min-h-16 rounded-md border border-border bg-transparent p-2 text-[13px]" aria-label={tr("diagnosticsDialog.problem_description")} placeholder={tr("diagnosticsDialog.problem_description")} value={note} onChange={(e) => setNote(e.target.value)} />
        {status && <p className="selectable text-xs text-text-muted">{status}</p>}
        <div className="flex justify-end gap-1.5">
          <Button size="sm" variant="secondary" onClick={() => void openUrl(ISSUES).catch((e) => setStatus(String(e)))}>{tr("diagnosticsDialog.open_an_issue")}</Button>
          <Button size="sm" disabled={!files} onClick={() => void write()}>{tr("diagnosticsDialog.save_zip")}</Button>
        </div>
      </div>
    </AppModal>
  );
}
