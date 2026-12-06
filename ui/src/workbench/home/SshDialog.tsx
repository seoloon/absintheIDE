import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../../lib/AppModal";
import { core, onCore } from "../../lib/core";

type Prompt = { id: string; alias: string; prompt: { kind: "hostKey"; host: string; fingerprint: string; keyType: string } | { kind: "passphrase"; key: string } | { kind: "password"; user: string; host: string } };

/** « Se connecter en SSH »: a host of `~/.ssh/config` (or `user@host`), then the folder on it. The host key, the passphrase
 * and the password are asked here, never kept. `onDone` gets the `ssh://alias/path` address to open. */
export function SshDialog({ windowLabel, onClose, onDone }: { windowLabel: string; onClose: () => void; onDone: (uri: string) => void }) {
  const [hosts, setHosts] = useState<string[]>([]);
  const [alias, setAlias] = useState("");
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<Prompt | null>(null);
  const [secret, setSecret] = useState("");
  useEffect(() => { void core.sshHosts().then(setHosts); }, []);
  useEffect(() => { const off = onCore(windowLabel, (e) => { if (e.type === "sshPrompt") { setSecret(""); setAsk(e as unknown as Prompt); } }); return () => void off.then((f) => f()); }, [windowLabel]);
  const answer = (yes: boolean, s?: string) => { if (ask) void core.sshAnswer(ask.id, yes, s); setAsk(null); };
  const start = () => {
    setBusy(true); setError(null);
    core.sshConnect(windowLabel, alias.trim()).then(
      () => onDone(`ssh://${alias.trim()}${path.startsWith("/") ? path : "/" + path}`),
      (e) => { setError(String(e)); setBusy(false); },
    );
  };
  const p = ask?.prompt;
  return (
    <AppModal onClose={onClose} labelledBy="ssh-title">
      <form className="flex w-[520px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (!busy && alias.trim() && !ask) start(); }}>
        <h1 id="ssh-title" className="text-base font-semibold">Se connecter en SSH</h1>
        <TextField label="Hôte" mono value={alias} onChange={(e) => setAlias(e.target.value)} list="ssh-hosts" placeholder="vps" autoFocus disabled={busy} />
        <datalist id="ssh-hosts">{hosts.map((h) => <option key={h} value={h} />)}</datalist>
        <TextField label="Dossier sur l'hôte (chemin absolu)" placeholder="/srv/projet" mono value={path} onChange={(e) => setPath(e.target.value)} disabled={busy} />
        {p?.kind === "hostKey" && (
          <div className="flex flex-col gap-2 rounded-md border border-border bg-surface-raised p-3 text-[12.5px]">
            <p>L'authenticité de <b>{p.host}</b> n'est pas établie. Empreinte {p.keyType} :</p>
            <p className="selectable break-all font-mono text-[11.5px]">{p.fingerprint}</p>
            <div className="flex gap-2"><Button type="button" onClick={() => answer(true)}>Faire confiance et continuer</Button><Button type="button" variant="secondary" onClick={() => answer(false)}>Refuser</Button></div>
          </div>
        )}
        {(p?.kind === "password" || p?.kind === "passphrase") && (
          <div className="flex flex-col gap-2 rounded-md border border-border bg-surface-raised p-3 text-[12.5px]">
            <TextField label={p.kind === "password" ? `Mot de passe de ${p.user}@${p.host}` : `Phrase secrète de ${p.key}`} type="password" value={secret} onChange={(e) => setSecret(e.target.value)} autoFocus />
            <div className="flex gap-2"><Button type="button" onClick={() => answer(true, secret)}>Valider</Button><Button type="button" variant="secondary" onClick={() => answer(false)}>Annuler</Button></div>
          </div>
        )}
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" onClick={onClose}>Annuler</Button>
          <Button type="submit" disabled={busy || !alias.trim() || !path.trim()}>{busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}Se connecter</Button>
        </div>
      </form>
    </AppModal>
  );
}
