import { useEffect, useState } from "react";
import { core } from "../lib/core";
import { LoaderCircle } from "lucide-react";
import { Button, Switch, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { db } from "./dbStore";
import { ENGINES, type Engine, type Profile, type SslMode } from "./dbModel";

const blank = (engine: Engine = "postgres"): Profile => ({ id: "", name: "", engine, host: "localhost", port: ENGINES[engine].port, database: null, user: null, ssl: "prefer", readOnly: false, production: false });
const select = "h-9 rounded-md border border-border bg-surface-raised px-2 text-[13px] text-text";
const SSL: [SslMode, string][] = [["prefer", "Chiffrer si possible"], ["require", "Chiffrer (sans vérifier le serveur)"], ["verify-full", "Chiffrer et vérifier le serveur"], ["disable", "Sans chiffrement"]];

/** « Nouvelle connexion » / « Modifier »: the form, « Coller une URL » and « Tester ». The password is sent once, to the
 * keychain; it is never read back (an empty field keeps the saved one). */
export function ConnectionDialog({ initial, hasSecret, onClose }: { initial?: Profile; hasSecret?: boolean; onClose: () => void }) {
  const [p, setP] = useState<Profile>(initial ?? blank());
  const [password, setPassword] = useState("");
  const [forget, setForget] = useState(false);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState<"test" | "save" | null>(null);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [hosts, setHosts] = useState<string[]>([]);
  useEffect(() => { void core.sshHosts().then(setHosts); }, []);
  const set = <K extends keyof Profile>(k: K, v: Profile[K]) => setP((o) => ({ ...o, [k]: v }));
  const file = p.engine === "sqlite";
  const ready = p.name.trim() !== "" && (file ? !!p.path : !!p.host) && !busy;
  const secret = forget ? "" : password === "" ? null : password;

  const paste = () => db.parseUrl(url).then(({ profile, password: pw }) => {
    setP((o) => ({ ...o, ...profile, id: o.id, name: o.name || profile.name, readOnly: o.readOnly, production: o.production }));
    if (pw) setPassword(pw);
    setUrl("");
    setMessage(null);
  }, (e) => setMessage({ ok: false, text: String(e) }));
  const test = () => { setBusy("test"); setMessage(null); db.test(p, secret).then((t) => setMessage({ ok: true, text: t }), (e) => setMessage({ ok: false, text: String(e) })).finally(() => setBusy(null)); };
  const save = () => { setBusy("save"); db.save(p, secret).then(onClose, (e) => { setMessage({ ok: false, text: String(e) }); setBusy(null); }); };

  return (
    <AppModal onClose={() => !busy && onClose()} labelledBy="db-conn-title">
      <form className="flex max-h-[85vh] w-[540px] max-w-full flex-col gap-3 overflow-auto p-6" onSubmit={(e) => { e.preventDefault(); if (ready) save(); }}>
        <h1 id="db-conn-title" className="text-base font-semibold">{initial?.id ? "Modifier la connexion" : "Nouvelle connexion"}</h1>
        {!initial?.id && (
          <div className="flex items-end gap-2">
            <TextField label="Coller une URL" mono className="flex-1" placeholder="postgres://utilisateur@hôte:5432/base" value={url} onChange={(e) => setUrl(e.target.value)} />
            <Button type="button" variant="secondary" disabled={!url.trim()} onClick={() => void paste()}>Remplir</Button>
          </div>
        )}
        <div className="flex gap-3">
          <TextField label="Nom" className="flex-1" value={p.name} onChange={(e) => set("name", e.target.value)} autoFocus />
          <label className="flex flex-col gap-1 text-[12px] text-text-muted">Moteur
            <select className={select} value={p.engine} onChange={(e) => { const engine = e.target.value as Engine; setP((o) => ({ ...o, engine, port: ENGINES[engine].port })); }}>
              {(Object.keys(ENGINES) as Engine[]).map((k) => <option key={k} value={k}>{ENGINES[k].label}</option>)}
            </select>
          </label>
        </div>
        {file ? (
          <TextField label="Fichier" mono value={p.path ?? ""} onChange={(e) => set("path", e.target.value)} />
        ) : (
          <>
            <div className="flex gap-3">
              <TextField label="Hôte" mono className="flex-1" value={p.host ?? ""} onChange={(e) => set("host", e.target.value)} />
              <TextField label="Port" mono className="w-24" value={p.port ?? ""} onChange={(e) => set("port", e.target.value ? Number(e.target.value.replace(/\D/g, "")) : null)} />
            </div>
            <div className="flex gap-3">
              <TextField label={p.engine === "redis" ? "Numéro de base" : "Base"} mono className="flex-1" value={(p.engine === "redis" ? p.redisDb : p.database) ?? ""}
                onChange={(e) => p.engine === "redis" ? set("redisDb", e.target.value ? Number(e.target.value.replace(/\D/g, "")) : null) : set("database", e.target.value || null)} />
              <TextField label="Utilisateur" mono className="flex-1" value={p.user ?? ""} onChange={(e) => set("user", e.target.value || null)} />
            </div>
            <TextField label="Mot de passe" type="password" autoComplete="off" value={password} onChange={(e) => { setPassword(e.target.value); setForget(false); }}
              placeholder={hasSecret && !forget ? "Enregistré dans le trousseau : laissez vide pour le garder" : "Enregistré dans le trousseau du système"} />
            {hasSecret && <label className="flex items-center gap-2 text-[12px] text-text-muted"><input type="checkbox" checked={forget} onChange={(e) => { setForget(e.target.checked); if (e.target.checked) setPassword(""); }} />Oublier le mot de passe enregistré</label>}
            <label className="flex flex-col gap-1 text-[12px] text-text-muted">Passer par un hôte SSH
              <select className={select} value={p.ssh ?? ""} onChange={(e) => set("ssh", e.target.value || null)}>
                <option value="">Non : connexion directe</option>
                {[...new Set([...(p.ssh ? [p.ssh] : []), ...hosts])].map((h) => <option key={h} value={h}>{h}</option>)}
              </select>
              {p.ssh && <span>L'hôte et le port ci-dessus sont ceux vus depuis « {p.ssh} » (souvent localhost). Connectez d'abord l'hôte : « Se connecter en SSH » sur l'accueil.</span>}
            </label>
            <label className="flex flex-col gap-1 text-[12px] text-text-muted">Chiffrement
              <select className={select} value={p.ssl} onChange={(e) => set("ssl", e.target.value as SslMode)}>{SSL.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
            </label>
          </>
        )}
        <div className="flex flex-col gap-2 text-[12.5px]">
          <div className="flex items-center gap-2"><Switch label="Lecture seule" checked={p.readOnly} onChange={(v) => set("readOnly", v)} /><span onClick={() => set("readOnly", !p.readOnly)} className="cursor-default">Lecture seule <span className="text-text-muted">— le serveur refuse aussi toute écriture</span></span></div>
          <div className="flex items-center gap-2"><Switch label="Production" checked={p.production} onChange={(v) => set("production", v)} /><span onClick={() => set("production", !p.production)} className="cursor-default">Production <span className="text-text-muted">— toute écriture demande une confirmation</span></span></div>
        </div>
        {message && <p className={`selectable whitespace-pre-wrap break-words text-[12px] ${message.ok ? "text-accent" : "text-danger"}`}>{message.text}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" disabled={!ready} onClick={test}>{busy === "test" && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}Tester</Button>
          <Button type="button" variant="secondary" disabled={!!busy} onClick={onClose}>Annuler</Button>
          <Button type="submit" disabled={!ready}>{busy === "save" && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}Enregistrer</Button>
        </div>
      </form>
    </AppModal>
  );
}
