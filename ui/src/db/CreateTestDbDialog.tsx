import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { Button, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { onCore } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { db } from "./dbStore";
import { EnvPreview } from "./EnvPreview";
import { ENGINES, type Profile, type ProvisionPlanInfo, type ProvisionSpec } from "./dbModel";
import { tr } from "../lib/i18n.ts";

const VERSIONS: Record<ProvisionSpec["engine"], string> = { postgres: "17-alpine", mysql: "8.4", mariadb: "11", redis: "7-alpine" };
const select = "h-9 rounded-md border border-border bg-surface-raised px-2 text-[13px] text-text";

/** « Créer une base de test »: a Docker container for this project (a free port on 127.0.0.1, credentials in the keychain,
 * temporary: removed when the project closes; or persistent with a named volume), added as a connection; then the
 * variable it can write to the project's `.env`, shown as a diff first. */
export function CreateTestDbDialog({ onClose }: { onClose: () => void }) {
  const { windowLabel } = useWorkbench();
  const [spec, setSpec] = useState<ProvisionSpec>({ engine: "postgres", version: VERSIONS.postgres, name: "test", persistent: false });
  const [variable, setVariable] = useState("DATABASE_URL");
  const [plan, setPlan] = useState<ProvisionPlanInfo | null>(null);
  const [steps, setSteps] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [created, setCreated] = useState<Profile | null>(null);

  useEffect(() => { void db.provisionPlan(spec).then((p) => { setPlan(p); setError(null); }, (e) => { setPlan(null); setError(String(e)); }); }, [spec]);
  useEffect(() => { const off = onCore(windowLabel, (e) => { if (e.type === "dbProvision") setSteps((s) => [...s.slice(-4), e.step]); }); return () => void off.then((f) => f()); }, [windowLabel]);

  const create = () => { setBusy(true); setError(null); db.provision(windowLabel, spec).then(setCreated, (e) => { setError(String(e)); setBusy(false); }); };
  if (created) return <EnvPreview connection={created} defaultVariable={spec.engine === "redis" ? "REDIS_URL" : variable} onClose={onClose} />;
  return (
    <AppModal onClose={() => !busy && onClose()} labelledBy="db-test-title">
      <form className="flex w-[520px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); if (!busy && plan) create(); }}>
        <h1 id="db-test-title" className="text-base font-semibold">{tr("createTestDbDialog.create_a_test_database")}</h1>
        <div className="flex gap-3">
          <label className="flex flex-col gap-1 text-[12px] text-text-muted">{tr("createTestDbDialog.engine")}
            <select className={select} value={spec.engine} onChange={(e) => { const engine = e.target.value as ProvisionSpec["engine"]; setSpec((s) => ({ ...s, engine, version: VERSIONS[engine] })); }}>
              {(["postgres", "mysql", "mariadb", "redis"] as const).map((k) => <option key={k} value={k}>{ENGINES[k].label}</option>)}
            </select>
          </label>
          <TextField label={tr("createTestDbDialog.image_version")} mono className="flex-1" value={spec.version} onChange={(e) => setSpec((s) => ({ ...s, version: e.target.value }))} />
        </div>
        <TextField label={tr("createTestDbDialog.name")} className="flex-1" value={spec.name} onChange={(e) => setSpec((s) => ({ ...s, name: e.target.value }))} autoFocus />
        <fieldset className="flex flex-col gap-1.5 text-[13px]">
          <label className="flex items-center gap-2"><input type="radio" checked={!spec.persistent} onChange={() => setSpec((s) => ({ ...s, persistent: false }))} />{tr("createTestDbDialog.temporary")}{" "}<span className="text-text-muted">{tr("createTestDbDialog.deleted_when_the_project_closes")}</span></label>
          <label className="flex items-center gap-2"><input type="radio" checked={spec.persistent} onChange={() => setSpec((s) => ({ ...s, persistent: true }))} />{tr("createTestDbDialog.persistent")}{" "}<span className="text-text-muted">{tr("createTestDbDialog.keeps_its_data_in_a")}</span></label>
        </fieldset>
        <TextField label={tr("createTestDbDialog.variable_to_write_in_env")} mono value={variable} onChange={(e) => setVariable(e.target.value)} />
        {plan && <p className="selectable rounded-md bg-surface-raised px-3 py-2 text-[12px] text-text-muted">{plan.summary}</p>}
        {steps.length > 0 && <pre className="selectable max-h-24 overflow-hidden whitespace-pre-wrap font-mono text-[11px] text-text-muted">{steps.join("\n")}</pre>}
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>{tr("createTestDbDialog.cancel")}</Button>
          <Button type="submit" disabled={busy || !plan || !spec.name.trim()}>{busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}{tr("createTestDbDialog.create")}</Button>
        </div>
      </form>
    </AppModal>
  );
}
