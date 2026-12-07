import { useEffect, useState } from "react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { db } from "./dbStore";
import type { EnvDiff, Profile } from "./dbModel";
import { tr } from "../lib/i18n.ts";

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
        <h1 id="env-preview-title" className="text-base font-semibold">{tr("envPreview.connection_ready", { name: connection.name })}</h1>
        <p className="text-[12.5px] text-text-muted">{tr("envPreview.the_connection_is_added_write")}</p>
        <div className="flex gap-3">
          <TextField label={tr("envPreview.file")} mono className="w-40" value={file} onChange={(e) => setFile(e.target.value)} />
          <TextField label="Variable" mono className="flex-1" value={variable} onChange={(e) => setVariable(e.target.value)} />
        </div>
        {diff?.ignored === false && (
          <p className="selectable rounded-md border border-accent-2/50 px-3 py-2 text-[12px] text-accent-2">
            {tr("envPreview.this_file_is_not_ignored")}
            {file === ".env" && <> <button type="button" className="underline" onClick={() => setFile(".env.local")}>{tr("envPreview.use_env_local")}</button></>}
          </p>
        )}
        <pre className="selectable max-h-48 overflow-auto rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px]">
          {lines.map((l, i) => <div key={i} className={old.has(l) ? "text-text-muted" : "text-accent"}>{old.has(l) ? "  " : "+ "}{l.replace(/(:\/\/[^:/@\s]*:)[^@\s]*@/, "$1••••@")}</div>)}
        </pre>
        {diff?.replaced && <p className="text-[12px] text-text-muted">{tr("envPreview.the_variable_already_exists_its")}</p>}
        <div className="flex justify-end gap-2">
          <Button variant="secondary" onClick={onClose}>{tr("envPreview.do_not_write")}</Button>
          <Button disabled={!diff} onClick={() => void apply()}>{tr("envPreview.write_to")}{" "}{file}</Button>
        </div>
      </div>
    </AppModal>
  );
}
