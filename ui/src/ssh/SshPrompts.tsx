import { useEffect, useState } from "react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { core, onCore } from "../lib/core";

type Ask = { id: string; alias: string; prompt: { kind: "hostKey"; host: string; fingerprint: string; keyType: string } | { kind: "passphrase"; key: string } | { kind: "password"; user: string; host: string } };

/** The questions of an SSH connection (host key, passphrase, password), whichever window or moment they come from
 * (the first connection, or a reconnection after the link dropped). Nothing is answered by itself and nothing typed is
 * kept: the answer goes to the core once. */
export function SshPrompts({ windowLabel }: { windowLabel: string }) {
  const [queue, setQueue] = useState<Ask[]>([]);
  const [secret, setSecret] = useState("");
  useEffect(() => { const off = onCore(windowLabel, (e) => { if (e.type === "sshPrompt") setQueue((q) => [...q, e as unknown as Ask]); }); return () => void off.then((f) => f()); }, [windowLabel]);
  const ask = queue[0];
  if (!ask) return null;
  const p = ask.prompt;
  const answer = (yes: boolean, s?: string) => { void core.sshAnswer(ask.id, yes, s); setSecret(""); setQueue((q) => q.slice(1)); };
  return (
    <AppModal onClose={() => answer(false)} labelledBy="ssh-ask-title">
      <form className="flex w-[480px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (p.kind !== "hostKey") answer(true, secret); }}>
        <h1 id="ssh-ask-title" className="text-base font-semibold">{p.kind === "hostKey" ? `Faire confiance à « ${ask.alias} » ?` : `Connexion à « ${ask.alias} »`}</h1>
        {p.kind === "hostKey" ? (
          <>
            <p className="text-[13px]">L'authenticité de <b>{p.host}</b> n'est pas établie. Comparez cette empreinte {p.keyType} avec celle de votre serveur avant de continuer :</p>
            <p className="selectable break-all rounded-md border border-border bg-surface-raised p-2 font-mono text-[11.5px]">{p.fingerprint}</p>
            <div className="flex justify-end gap-2"><Button type="button" variant="secondary" onClick={() => answer(false)}>Refuser</Button><Button type="button" onClick={() => answer(true)}>Faire confiance et continuer</Button></div>
          </>
        ) : (
          <>
            <TextField label={p.kind === "password" ? `Mot de passe de ${p.user}@${p.host}` : `Phrase secrète de ${p.key}`} type="password" autoComplete="off" value={secret} onChange={(e) => setSecret(e.target.value)} autoFocus />
            <p className="text-[12px] text-text-muted">Il n'est pas enregistré : il sera redemandé à chaque connexion.</p>
            <div className="flex justify-end gap-2"><Button type="button" variant="secondary" onClick={() => answer(false)}>Annuler</Button><Button type="submit">Valider</Button></div>
          </>
        )}
      </form>
    </AppModal>
  );
}
