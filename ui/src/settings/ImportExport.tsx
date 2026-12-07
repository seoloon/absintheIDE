import { useState, type ComponentType, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Button, useDialogs } from "@coresys/cscl-ui";

type RowProps = { label: string; hint?: string; children: ReactNode };

/** « Exporter / Importer »: the settings files, never a secret. */
export function ImportExport({ Row }: { Row: ComponentType<RowProps> }) {
  const [status, setStatus] = useState("Réglages, raccourcis, langages, agents et MCP. Aucun secret.");
  const dialogs = useDialogs();
  const filters = [{ name: "Réglages Absinthe", extensions: ["json"] }];
  const run = (action: () => Promise<unknown>) => () => void action().catch((e) => setStatus(String(e)));
  const doExport = async () => {
    const dest = await save({ defaultPath: `absinthe-reglages-${new Date().toISOString().slice(0, 10)}.json`, filters });
    if (!dest) return;
    const skipped = await invoke<string[]>("settings_export", { dest });
    setStatus(skipped.length ? `Exporté sans ${skipped.join(", ")} : un secret y est écrit en clair.` : "Exporté.");
  };
  const doImport = async () => {
    const path = await open({ filters });
    if (!path) return;
    const files = await invoke<string[]>("settings_import_preview", { path });
    const ok = await dialogs.confirm({ title: "Importer ces réglages ?", body: `Remplacés : ${files.join(", ")}.`, confirmLabel: "Importer", destructive: false });
    if (ok !== true) return;
    await invoke("settings_import", { path });
    setStatus("Importé. Redémarrez Absinthe pour tout appliquer.");
  };
  const undo = async () => {
    await invoke("settings_import", { path: null });
    setStatus("Import annulé. Redémarrez Absinthe.");
  };
  return (
    <Row label="Exporter et importer" hint={status}>
      <div className="flex flex-wrap gap-1.5">
        <Button size="sm" variant="secondary" onClick={run(doExport)}>Exporter…</Button>
        <Button size="sm" variant="secondary" onClick={run(doImport)}>Importer…</Button>
        <Button size="sm" variant="secondary" onClick={run(undo)}>Annuler l’import</Button>
      </div>
    </Row>
  );
}
