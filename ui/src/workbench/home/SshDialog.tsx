import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../../lib/AppModal";
import { core } from "../../lib/core";
import { SshHostsDialog } from "../../ssh/SshHostsDialog";
import { tr } from "../../lib/i18n.ts";

/** « Se connecter en SSH »: a host of `~/.ssh/config` (or `user@host`), then the folder on it. The host key, the passphrase
 * and the password are asked in their own card (`SshPrompts`), never kept. `onDone` gets the `ssh://alias/path` address to open. */
export function SshDialog({ windowLabel, onClose, onDone }: { windowLabel: string; onClose: () => void; onDone: (uri: string) => void }) {
  const [hosts, setHosts] = useState<string[]>([]);
  const [alias, setAlias] = useState("");
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [manage, setManage] = useState(false);
  useEffect(() => { void core.sshHosts().then(setHosts); }, []);
  const start = () => {
    setBusy(true); setError(null);
    core.sshConnect(windowLabel, alias.trim()).then(
      () => onDone(`ssh://${alias.trim()}${path.startsWith("/") ? path : "/" + path}`),
      (e) => { setError(String(e)); setBusy(false); },
    );
  };
  return (
    <AppModal onClose={onClose} labelledBy="ssh-title">
      <form className="flex w-[520px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (!busy && alias.trim()) start(); }}>
        <h1 id="ssh-title" className="text-base font-semibold">{tr("sshDialog.connect_over_ssh")}</h1>
        <TextField label={tr("sshDialog.host")} mono value={alias} onChange={(e) => setAlias(e.target.value)} list="ssh-hosts" placeholder="vps" autoFocus disabled={busy} />
        <datalist id="ssh-hosts">{hosts.map((h) => <option key={h} value={h} />)}</datalist>
        <TextField label={tr("sshDialog.folder_on_the_host_absolute")} placeholder={tr("sshDialog.path_example")} mono value={path} onChange={(e) => setPath(e.target.value)} disabled={busy} />
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex items-center justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" className="mr-auto" onClick={() => setManage(true)}>{tr("sshDialog.manage_hosts")}</Button>
          <Button type="button" variant="secondary" onClick={onClose}>{tr("sshDialog.cancel")}</Button>
          <Button type="submit" disabled={busy || !alias.trim() || !path.trim()}>{busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}{tr("sshDialog.connect")}</Button>
        </div>
      </form>
      {manage && <SshHostsDialog windowLabel={windowLabel} onClose={() => setManage(false)} />}
    </AppModal>
  );
}
