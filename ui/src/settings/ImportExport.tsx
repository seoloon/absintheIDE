import { useState, type ComponentType, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Button, useDialogs } from "@coresys/cscl-ui";

type RowProps = { label: string; hint?: string; children: ReactNode };
const PARTS: [string, string][] = [
  ["settings", "Réglages"], ["keybindings", "Raccourcis"], ["languages", "Langages"], ["agents", "Agents"],
  ["mcp", "Serveurs MCP"], ["layouts", "Dispositions des projets"], ["plugins", "Liste des plugins"],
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
  const [status, setStatus] = useState("Ce qui est coché est exporté. Aucun secret.");
  const [chosen, setChosen] = useState(PARTS.map(([id]) => id));
  const [incoming, setIncoming] = useState<(Preview & { path: string; chosen: string[] }) | null>(null);
  const dialogs = useDialogs();
  const filters = [{ name: "Réglages Absinthe", extensions: ["json"] }];
  const run = (action: () => Promise<unknown>) => () => void action().catch((e) => setStatus(String(e)));
  const doExport = async () => {
    const dest = await save({ defaultPath: `absinthe-reglages-${new Date().toISOString().slice(0, 10)}.json`, filters });
    if (!dest) return;
    const skipped = await invoke<string[]>("settings_export", { dest, parts: chosen });
    setStatus(skipped.length ? `Exporté sans ${skipped.join(", ")} : un secret y est écrit en clair.` : "Exporté.");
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
      const ok = await dialogs.confirm({ title: "Importer ces réglages ?", body: `Remplacés : ${names.join(", ")}.`, confirmLabel: "Importer", destructive: false });
      if (ok !== true) return;
      await invoke("settings_import", { path: incoming.path, parts: incoming.chosen });
    }
    const plugins = incoming.chosen.includes("plugins") ? incoming.plugins : [];
    setStatus([names.length ? "Importé. Redémarrez Absinthe pour tout appliquer." : "",
      plugins.length ? `Plugins à installer vous-même : ${plugins.map((p) => `${p.id} ${p.version}`).join(", ")}.` : ""].join(" ").trim());
    setIncoming(null);
  };
  const undo = async () => {
    await invoke("settings_import", { path: null });
    setStatus("Import annulé. Redémarrez Absinthe.");
  };
  return (
    <Row label="Exporter et importer" hint={status}>
      <div className="flex flex-col gap-2">
        <Parts among={PARTS.map(([id]) => id)} chosen={chosen} onChange={setChosen} />
        <div className="flex flex-wrap gap-1.5">
          <Button size="sm" variant="secondary" disabled={!chosen.length} onClick={run(doExport)}>Exporter…</Button>
          <Button size="sm" variant="secondary" onClick={run(pick)}>Importer…</Button>
          <Button size="sm" variant="secondary" onClick={run(undo)}>Annuler l’import</Button>
        </div>
        {incoming && (
          <div className="flex flex-col gap-2 rounded-md border border-border p-2">
            <p className="text-xs text-text-muted">Contenu du fichier : cochez ce qui doit être repris. Fermez les projets dont vous reprenez la disposition.</p>
          {incoming.runs.some((r) => incoming.chosen.includes(r.part)) && (
            <div className="rounded-md border border-border p-2 text-xs">
              <p>Programmes que l’IDE pourra lancer et adresses qu’il pourra contacter. Ne reprenez que d’un fichier de confiance.</p>
              <ul className="selectable mt-1 max-h-32 overflow-auto font-mono">
                {incoming.runs.filter((r) => incoming.chosen.includes(r.part)).map((r, n) => <li key={n}>{r.part} : {r.what}</li>)}
              </ul>
            </div>
          )}
            <Parts among={incoming.parts} chosen={incoming.chosen} onChange={(c) => setIncoming({ ...incoming, chosen: c })} />
            <div className="flex gap-1.5">
              <Button size="sm" disabled={!incoming.chosen.length} onClick={run(doImport)}>Reprendre</Button>
              <Button size="sm" variant="ghost" onClick={() => setIncoming(null)}>Annuler</Button>
            </div>
          </div>
        )}
      </div>
    </Row>
  );
}
