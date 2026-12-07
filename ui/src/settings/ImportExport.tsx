import { useState, type ComponentType, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Button, useDialogs } from "@coresys/cscl-ui";
import { tr } from "../lib/i18n.ts";

type RowProps = { label: string; hint?: string; children: ReactNode };
const PARTS: [string, string][] = [
  ["settings", tr("importExport.settings")], ["keybindings", tr("importExport.shortcuts")], ["languages", tr("importExport.languages")], ["agents", "Agents"],
  ["mcp", tr("importExport.mcp_servers")], ["layouts", tr("importExport.project_layouts")], ["plugins", tr("importExport.plugin_list")],
];
interface Preview { runs: { part: string; what: string }[]; parts: string[]; plugins: { id: string; version: string; origin: string | null }[] }

function Parts({ among, chosen, onChange }: { among: string[]; chosen: string[]; onChange: (c: string[]) => void }) {
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1">
      {PARTS.filter(([id]) => among.includes(id)).map(([id, label]) => (
        <label key={id} className="flex items-center gap-1.5 text-xs">
          <input type="checkbox" checked={chosen.includes(id)} onChange={(e) => onChange(e.target.checked ? [...chosen, id] : chosen.filter((c) => c !== id))} />
          {label}
        </label>
      ))}
    </div>
  );
}

/** « Exporter / Importer »: the chosen parts of the settings, never a secret. */
export function ImportExport({ Row }: { Row: ComponentType<RowProps> }) {
  const [status, setStatus] = useState(tr("importExport.what_is_checked_is_exported"));
  const [chosen, setChosen] = useState(PARTS.map(([id]) => id));
  const [incoming, setIncoming] = useState<(Preview & { path: string; chosen: string[] }) | null>(null);
  const dialogs = useDialogs();
  const filters = [{ name: tr("importExport.absinthe_settings"), extensions: ["json"] }];
  const run = (action: () => Promise<unknown>) => () => void action().catch((e) => setStatus(String(e)));
  const doExport = async () => {
    const dest = await save({ defaultPath: `absinthe-reglages-${new Date().toISOString().slice(0, 10)}.json`, filters });
    if (!dest) return;
    const skipped = await invoke<string[]>("settings_export", { dest, parts: chosen });
    setStatus(skipped.length ? tr("importExport.exported_without_a_secret_is", { value: skipped.join(", ") }) : tr("importExport.exported"));
  };
  const pick = async () => {
    const path = await open({ filters });
    if (!path) return;
    const preview = await invoke<Preview>("settings_import_preview", { path });
    setIncoming({ ...preview, path, chosen: preview.parts });
  };
  const doImport = async () => {
    if (!incoming) return;
    const names = PARTS.filter(([id]) => incoming.chosen.includes(id) && id !== "plugins").map(([, l]) => l);
    if (names.length) {
      const ok = await dialogs.confirm({ title: tr("importExport.import_these_settings"), body: tr("importExport.replaced", { value: names.join(", ") }), confirmLabel: tr("importExport.import"), destructive: false });
      if (ok !== true) return;
      await invoke("settings_import", { path: incoming.path, parts: incoming.chosen });
    }
    const plugins = incoming.chosen.includes("plugins") ? incoming.plugins : [];
    setStatus([names.length ? tr("importExport.imported_restart_absinthe_to_apply") : "",
      plugins.length ? tr("importExport.plugins_to_install_yourself", { value: plugins.map((p) => `${p.id} ${p.version}`).join(", ") }) : ""].join(" ").trim());
    setIncoming(null);
  };
  const undo = async () => {
    await invoke("settings_import", { path: null });
    setStatus(tr("importExport.import_undone_restart_absinthe"));
  };
  return (
    <Row label={tr("importExport.export_and_import")} hint={status}>
      <div className="flex flex-col gap-2">
        <Parts among={PARTS.map(([id]) => id)} chosen={chosen} onChange={setChosen} />
        <div className="flex flex-wrap gap-1.5">
          <Button size="sm" variant="secondary" disabled={!chosen.length} onClick={run(doExport)}>{tr("importExport.export")}</Button>
          <Button size="sm" variant="secondary" onClick={run(pick)}>{tr("importExport.import_2")}</Button>
          <Button size="sm" variant="secondary" onClick={run(undo)}>{tr("importExport.undo_import")}</Button>
        </div>
        {incoming && (
          <div className="flex flex-col gap-2 rounded-md border border-border p-2">
            <p className="text-xs text-text-muted">{tr("importExport.file_contents_check_what_should")}</p>
          {incoming.runs.some((r) => incoming.chosen.includes(r.part)) && (
            <div className="rounded-md border border-border p-2 text-xs">
              <p>{tr("importExport.programs_the_ide_will_be")}</p>
              <ul className="selectable mt-1 max-h-32 overflow-auto font-mono">
                {incoming.runs.filter((r) => incoming.chosen.includes(r.part)).map((r, n) => <li key={n}>{r.part} : {r.what}</li>)}
              </ul>
            </div>
          )}
            <Parts among={incoming.parts} chosen={incoming.chosen} onChange={(c) => setIncoming({ ...incoming, chosen: c })} />
            <div className="flex gap-1.5">
              <Button size="sm" disabled={!incoming.chosen.length} onClick={run(doImport)}>{tr("importExport.take")}</Button>
              <Button size="sm" variant="ghost" onClick={() => setIncoming(null)}>{tr("importExport.cancel")}</Button>
            </div>
          </div>
        )}
      </div>
    </Row>
  );
}
