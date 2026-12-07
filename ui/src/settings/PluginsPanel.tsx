import { useEffect, useState, useSyncExternalStore } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Button, Switch, useDialogs } from "@coresys/cscl-ui";
import { settings, subscribeSettings, updateSettings } from "../lib/settings";
import { CHANGED, plugins, type Change, type Merged, type PluginInfo } from "../plugins/api";
import { permissionText } from "../plugins/permissionText";

const reason = (s: PluginInfo["status"]) =>
  s.kind === "incompatible" ? `Demande l’API ${s.needs} ; cet IDE fournit ${s.have}.`
  : s.kind === "missingDependency" ? `Il manque ${s.id} ${s.req}.`
  : s.kind === "cycle" ? "Dépendances en boucle."
  : null;

/** « Réglages › Plugins »: installed plugins, what they may do, and installing from a file or a folder. */
export function PluginsPanel() {
  const [list, setList] = useState<PluginInfo[] | null>(null);
  const [merged, setMerged] = useState<Merged | null>(null);
  const [error, setError] = useState("");
  const s = useSyncExternalStore(subscribeSettings, settings);
  const dialogs = useDialogs();
  useEffect(() => {
    const load = () => {
      void plugins.list().then(setList, (e) => setError(String(e)));
      void plugins.merged().then(setMerged, () => {});
    };
    load();
    window.addEventListener(CHANGED, load);
    return () => window.removeEventListener(CHANGED, load);
  }, []);
  const change = (c: Change) => void plugins.change(c).then(() => setError(""), (e) => setError(String(e)));

  const install = async (folder: boolean) => {
    try {
      const source = await open(folder ? { directory: true } : { filters: [{ name: "Plugin Absinthe", extensions: ["absplugin"] }] });
      if (!source) return;
      const plan = await plugins.plan(source);
      const ok = await dialogs.confirm({
        title: `Installer ${plan.name} ${plan.version} ?`,
        body: (
          <div className="flex flex-col gap-2 text-[13px]">
            <p>Éditeur déclaré : {plan.publisher}. Source non vérifiée.</p>
            {plan.newPermissions.length ? <ul className="list-disc pl-5">{plan.newPermissions.map((p) => <li key={p}>{permissionText(p)}</li>)}</ul> : <p>Aucune nouvelle permission.</p>}
          </div>
        ),
        confirmLabel: "Installer",
        destructive: false,
      });
      if (ok === true) change({ kind: "install", source, accepted: plan.newPermissions });
    } catch (e) {
      setError(String(e));
    }
  };

  const remove = async (p: PluginInfo) => {
    if ((await dialogs.confirm({ title: `Désinstaller ${p.name} ?`, body: "Ses données sont supprimées aussi.", confirmLabel: "Désinstaller" })) === true) change({ kind: "uninstall", id: p.id });
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-1.5">
        <Button size="sm" onClick={() => void install(false)}>Installer un fichier…</Button>
        <Button size="sm" variant="secondary" onClick={() => void install(true)}>Charger un dossier (développement)…</Button>
        <span className="text-xs text-text-muted">Les langages ajoutés prennent effet au prochain démarrage.</span>
      </div>
      {error && <p className="selectable text-xs text-danger">{error}</p>}
      {list?.length === 0 && <p className="text-xs text-text-muted">Aucun plugin installé.</p>}
      <div className="divide-y divide-border">
        {list?.map((p) => (
          <div key={p.id} className="flex flex-col gap-2 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <span className="min-w-0 flex-1 text-[13px]">
                {p.name} <span className="text-text-muted">{p.version} · {p.publisher}{p.dev ? " · développement" : ""}</span>
              </span>
              {p.canRollBack && <Button size="sm" variant="secondary" onClick={() => change({ kind: "rollback", id: p.id })}>Version précédente</Button>}
              <Button size="sm" variant="secondary" onClick={() => void remove(p)}>Désinstaller</Button>
              <Switch label={`Activer ${p.name}`} checked={p.enabled} onChange={(enabled) => change({ kind: "enable", id: p.id, enabled })} />
            </div>
            {p.description && <p className="text-xs text-text-muted">{p.description}</p>}
            {reason(p.status) && <p className="text-xs text-danger">{reason(p.status)}</p>}
            {p.granted.map((g) => (
              <div key={g} className="flex items-center gap-2 text-xs text-text-muted">
                <span className="min-w-0 flex-1">{permissionText(g)}</span>
                <button type="button" className="underline" onClick={() => change({ kind: "revoke", id: p.id, permission: g })}>Retirer</button>
              </div>
            ))}
            {merged?.problems.filter((x) => x.plugin === p.id).map((x) => <p key={x.message} className="text-xs text-danger">{x.message}</p>)}
          </div>
        ))}
      </div>
      {merged && merged.themes.length > 0 && (
        <label className="flex items-center gap-3 text-[13px]">
          Thème d’un plugin
          <select className="rounded-md border border-border bg-surface px-2 py-1" value={s.pluginTheme ?? ""} onChange={(e) => void updateSettings({ pluginTheme: e.target.value || null })}>
            <option value="">Aucun</option>
            {merged.themes.map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}
          </select>
        </label>
      )}
    </div>
  );
}
