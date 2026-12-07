import { useEffect, useRef, useState } from "react";
import { FolderOpen, LoaderCircle } from "lucide-react";
import { Button, TextField } from "@coresys/cscl-ui";
import { open as pickFolder } from "@tauri-apps/plugin-dialog";
import { AppModal } from "../../lib/AppModal";
import { core, onCore } from "../../lib/core";
import { tr } from "../../lib/i18n.ts";

/** « Cloner un dépôt »: the address and the parent folder; the user's `git` does the clone (its credentials), with its
 * progress shown and a cancel that removes the half-cloned folder. `onDone` gets the new folder. */
export function CloneDialog({ windowLabel, onClose, onDone }: { windowLabel: string; onClose: () => void; onDone: (path: string) => void }) {
  const [url, setUrl] = useState("");
  const [parent, setParent] = useState("");
  const [line, setLine] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const id = useRef(`clone-${Date.now()}`);
  useEffect(() => { const off = onCore(windowLabel, (e) => { if (e.type === "cloneProgress" && e.id === id.current) setLine(e.line); }); return () => void off.then((f) => f()); }, [windowLabel]);
  const choose = async () => { const f = await pickFolder({ directory: true, multiple: false }); if (f) setParent(f); };
  const start = () => {
    setBusy(true); setError(null);
    core.gitClone(windowLabel, id.current, url.trim(), parent).then(onDone, (e) => { setError(String(e)); setBusy(false); });
  };
  const cancel = () => { if (busy) void core.gitCloneCancel(id.current); else onClose(); };
  return (
    <AppModal onClose={cancel} labelledBy="clone-title">
      <form className="flex w-[520px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (!busy && url.trim() && parent) start(); }}>
        <h1 id="clone-title" className="text-base font-semibold">{tr("cloneDialog.clone_a_repository")}</h1>
        <TextField label={tr("cloneDialog.repository_address")} mono value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://github.com/…" autoFocus disabled={busy} />
        <div className="flex items-end gap-2">
          <TextField label={tr("cloneDialog.into_the_folder")} mono className="flex-1" value={parent} onChange={(e) => setParent(e.target.value)} disabled={busy} />
          <Button type="button" variant="secondary" disabled={busy} onClick={() => void choose()}><FolderOpen size={14} strokeWidth={1.75} />{tr("cloneDialog.browse")}</Button>
        </div>
        {busy && <p className="selectable truncate font-mono text-[11.5px] text-text-muted">{line || tr("cloneDialog.connecting")}</p>}
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" onClick={cancel}>{busy ? tr("cloneDialog.cancel_clone") : tr("cloneDialog.cancel")}</Button>
          <Button type="submit" disabled={busy || !url.trim() || !parent}>{busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}{tr("cloneDialog.clone")}</Button>
        </div>
      </form>
    </AppModal>
  );
}
