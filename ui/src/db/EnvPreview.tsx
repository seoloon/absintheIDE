import { useEffect, useState } from "react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { db } from "./dbStore";
import type { EnvDiff, Profile } from "./dbModel";

/** What writing the new connection's address to the project's `.env` would change, shown before anything is written. A
 * file Git does not ignore is flagged (it would carry the credentials into a commit) with `.env.local` proposed. */
export function EnvPreview({ connection, defaultVariable, onClose }: { connection: Profile; defaultVariable: string; onClose: () => void }) {
  const { windowLabel } = useWorkbench();
  const fail = useFail();
  const [file, setFile] = useState(".env");
  const [variable, setVariable] = useState(defaultVariable);
  const [url, setUrl] = useState<string | null>(null);
  const [diff, setDiff] = useState<EnvDiff | null>(null);
  useEffect(() => { void db.connectionUrl(connection.id).then(setUrl, fail); }, [connection.id]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (url) void db.envPreview(windowLabel, file, variable, url).then(setDiff, fail); }, [url, file, variable]); // eslint-disable-line react-hooks/exhaustive-deps
  const apply = () => url && db.envApply(windowLabel, file, variable, url).then(onClose, fail);
  const lines = diff ? diff.after.split("\n") : [];
  const old = new Set((diff?.before ?? "").split("\n"));
  return (
    <AppModal onClose={onClose} labelledBy="env-preview-title">
      <div className="flex w-[560px] max-w-full flex-col gap-3 p-6">
        <h1 id="env-preview-title" className="text-base font-semibold">« {connection.name} » est prête</h1>
        <p className="text-[12.5px] text-text-muted">La connexion est ajoutée. Voulez-vous écrire son adresse dans le fichier d’environnement du projet ? Le mot de passe est dans l’adresse : c’est un fichier à ne pas partager.</p>
        <div className="flex gap-3">
          <TextField label="Fichier" mono className="w-40" value={file} onChange={(e) => setFile(e.target.value)} />
          <TextField label="Variable" mono className="flex-1" value={variable} onChange={(e) => setVariable(e.target.value)} />
        </div>
        {diff?.ignored === false && (
          <p className="selectable rounded-md border border-accent-2/50 px-3 py-2 text-[12px] text-accent-2">
            Ce fichier n’est pas ignoré par Git : il pourrait être commité avec ses identifiants.
            {file === ".env" && <> <button type="button" className="underline" onClick={() => setFile(".env.local")}>Utiliser .env.local</button></>}
          </p>
        )}
        <pre className="selectable max-h-48 overflow-auto rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px]">
          {lines.map((l, i) => <div key={i} className={old.has(l) ? "text-text-muted" : "text-accent"}>{old.has(l) ? "  " : "+ "}{l.replace(/(:\/\/[^:/@\s]*:)[^@\s]*@/, "$1••••@")}</div>)}
        </pre>
        {diff?.replaced && <p className="text-[12px] text-text-muted">La variable existe déjà : sa valeur sera remplacée.</p>}
        <div className="flex justify-end gap-2">
          <Button variant="secondary" onClick={onClose}>Ne pas écrire</Button>
          <Button disabled={!diff} onClick={() => void apply()}>Écrire dans {file}</Button>
        </div>
      </div>
    </AppModal>
  );
}
