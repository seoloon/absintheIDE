import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { Button, Switch, useDialogs } from "@coresys/cscl-ui";
import { settings, subscribeSettings, updateSettings } from "../lib/settings";
import { plugins, type Browse, type Change, type IndexSource, type PluginInfo, type Source } from "../plugins/api";
import { permissionText } from "../plugins/permissionText";
import { pluginBindings } from "../plugins/contributions";
import { contributions, subscribeContributions } from "../plugins/store";
import { bindingsInUse, comboLabel, isMac } from "../workbench/keymap";
import { useKeybindings } from "../workbench/shortcuts";
import { useWorkbench } from "../workbench/context";
import { tr } from "../lib/i18n.ts";

const reason = (p: PluginInfo) =>
  p.revoked ? tr("pluginsPanel.version_withdrawn_by_the_index", { revoked: p.revoked })
  : p.status.kind === "incompatible" ? tr("pluginsPanel.requires_api_this_ide_provides", { needs: p.status.needs, have: p.status.have })
  : p.status.kind === "missingDependency" ? tr("pluginsPanel.is_missing", { id: p.status.id, req: p.status.req })
  : p.status.kind === "cycle" ? tr("pluginsPanel.circular_dependencies")
  : null;

const badge = (p: PluginInfo) => (p.dev ? tr("pluginsPanel.development") : !p.origin ? tr("pluginsPanel.unverified_file") : p.origin.startsWith("git:") ? tr("pluginsPanel.unverified_git") : tr("pluginsPanel.signed_index"));

const input = "min-w-56 flex-1 rounded-md border border-border bg-surface px-2 py-1 text-[13px]";

/** « Réglages › Plugins »: installed plugins and what they may do, catalogues of signed indexes, updates. */
export function PluginsPanel() {
  const { windowLabel } = useWorkbench();
  const [tab, setTab] = useState<"installed" | "browse">("installed");
  const [list, setList] = useState<PluginInfo[] | null>(null);
  const [browse, setBrowse] = useState<Browse | null>(null);
  const [indexes, setIndexes] = useState<IndexSource[]>([]);
  const [draft, setDraft] = useState<IndexSource>({ url: "", key: "" });
  const [git, setGit] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const merged = useSyncExternalStore(subscribeContributions, contributions);
  const s = useSyncExternalStore(subscribeSettings, settings);
  const keys = pluginBindings(merged, bindingsInUse(), useKeybindings().user, isMac);
  const dialogs = useDialogs();

  const load = useCallback(() => void plugins.list(windowLabel).then(setList, (e) => setError(String(e))), [windowLabel]);
  const refresh = useCallback(() => {
    setBusy(true);
    void plugins.browse().then(setBrowse, (e) => setError(String(e))).finally(() => setBusy(false));
  }, []);
  useEffect(() => {
    load();
    void plugins.indexes().then(setIndexes, (e) => setError(String(e)));
    const off = listen("plugins-changed", load);
    return () => void off.then((f) => f());
  }, [load]);
  // The catalogues are read when asked for: opening the tab is asking.
  useEffect(() => {
    if (tab === "browse" && indexes.length) refresh();
  }, [tab, indexes, refresh]);

  const change = (c: Change) => plugins.change(windowLabel, c).then(() => setError(""), (e) => setError(String(e)));

  const install = async (source: Source) => {
    try {
      setBusy(true);
      const planned = await plugins.plan(source);
      if (!planned.length) return;
      const ok = await dialogs.confirm({
        title: planned.length > 1 ? tr("pluginsPanel.install_plugins", { length: planned.length }) : tr("pluginsPanel.install", { name: planned[0].plan.name, version: planned[0].plan.version }),
        body: (
          <div className="flex flex-col gap-2 text-[13px]">
            {planned.map(({ plan, origin }) => (
              <div key={plan.id}>
                <p>{plan.name} {plan.version}{" "}{tr("pluginsPanel.declared_publisher")}{" "}{plan.publisher}{!origin || origin.startsWith("git:") ? tr("pluginsPanel.unverified_source") : ""}</p>
                {plan.newPermissions.length ? <ul className="list-disc pl-5">{plan.newPermissions.map((p) => <li key={p}>{permissionText(p)}</li>)}</ul> : <p className="text-text-muted">{tr("pluginsPanel.no_new_permission")}</p>}
              </div>
            ))}
          </div>
        ),
        confirmLabel: tr("pluginsPanel.install_2"),
        destructive: false,
      });
      if (ok !== true) return;
      for (const p of planned) await change({ kind: "install", source: p.source, accepted: p.plan.newPermissions, origin: p.origin });
      if (tab === "browse") refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const pickPath = async (folder: boolean) => {
    const path = await open(folder ? { directory: true } : { filters: [{ name: tr("pluginsPanel.absinthe_plugin"), extensions: ["absplugin"] }] });
    if (path) await install({ kind: "path", path });
  };

  const [journal, setJournal] = useState<{ id: string; text: string } | null>(null);
  const toggleLog = async (id: string) => setJournal(journal?.id === id ? null : { id, text: await plugins.log(id).catch(String) });

  const remove = async (p: PluginInfo) => {
    if ((await dialogs.confirm({ title: tr("pluginsPanel.uninstall", { name: p.name }), body: tr("pluginsPanel.its_data_is_deleted_too"), confirmLabel: tr("pluginsPanel.uninstall_2") })) === true) await change({ kind: "uninstall", id: p.id });
  };

  const saveIndexes = (next: IndexSource[]) => plugins.setIndexes(next).then(() => { setIndexes(next); setError(""); }, (e) => setError(String(e)));

  return (
    <div className="flex flex-col gap-4">
      <div className="flex gap-1.5" role="tablist">
        <Button size="sm" variant={tab === "installed" ? "primary" : "ghost"} onClick={() => setTab("installed")}>{tr("pluginsPanel.installed")}</Button>
        <Button size="sm" variant={tab === "browse" ? "primary" : "ghost"} onClick={() => setTab("browse")}>{tr("pluginsPanel.browse_and_update")}</Button>
      </div>
      {error && <p className="selectable text-xs text-danger">{error}</p>}
      {busy && <p className="text-xs text-text-muted">{tr("pluginsPanel.working")}</p>}

      {tab === "installed" && (
        <>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button size="sm" onClick={() => void pickPath(false)}>{tr("pluginsPanel.install_a_file")}</Button>
            <Button size="sm" variant="secondary" onClick={() => void pickPath(true)}>{tr("pluginsPanel.load_a_folder_development")}</Button>
            <input className={input} placeholder={tr("pluginsPanel.git_repository_address_https_or")} aria-label={tr("pluginsPanel.git_repository_address")} value={git} onChange={(e) => setGit(e.target.value)} />
            <Button size="sm" variant="secondary" disabled={!git.trim() || busy} onClick={() => void install({ kind: "git", url: git.trim() })}>{tr("pluginsPanel.install_from_git")}</Button>
          </div>
          <p className="text-xs text-text-muted">{tr("pluginsPanel.added_languages_take_effect_at")}</p>
          {list?.length === 0 && <p className="text-xs text-text-muted">{tr("pluginsPanel.no_plugin_installed")}</p>}
          <div className="divide-y divide-border">
            {list?.map((p) => (
              <div key={p.id} className="flex flex-col gap-2 py-3">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="min-w-0 flex-1 text-[13px]">{p.name} <span className="text-text-muted">{p.version} · {p.publisher} · {badge(p)}</span></span>
                  {p.failed && <Button size="sm" variant="secondary" onClick={() => void change({ kind: "retry", id: p.id })}>{tr("pluginsPanel.re_enable")}</Button>}
                  {p.canRollBack && <Button size="sm" variant="secondary" onClick={() => void change({ kind: "rollback", id: p.id })}>{tr("pluginsPanel.previous_version")}</Button>}
                  <Button size="sm" variant="secondary" onClick={() => void toggleLog(p.id)}>{tr("pluginsPanel.log")}</Button>
                  <Button size="sm" variant="secondary" onClick={() => void remove(p)}>{tr("pluginsPanel.uninstall_2")}</Button>
                  <Switch label={tr("pluginsPanel.enable", { name: p.name })} checked={p.enabled} onChange={(enabled) => void change({ kind: "enable", id: p.id, enabled })} />
                </div>
                {p.description && <p className="text-xs text-text-muted">{p.description}</p>}
                {p.failed && <p className="text-xs text-danger">{tr("pluginsPanel.stopped")}{" "}{p.failed}</p>}
                {journal?.id === p.id && <pre className="selectable max-h-40 overflow-auto rounded-md border border-border p-2 text-xs">{journal.text || tr("pluginsPanel.nothing_written")}</pre>}
                {reason(p) && <p className="text-xs text-danger">{reason(p)}</p>}
                {p.enabled && (
                  <label className="flex items-center gap-2 text-xs text-text-muted">
                    <input type="checkbox" checked={p.enabledHere} onChange={(e) => void change({ kind: "enableHere", id: p.id, enabled: e.target.checked })} />
                    {tr("pluginsPanel.active_in_this_project")}
                  </label>
                )}
                {p.granted.map((g) => (
                  <div key={g} className="flex items-center gap-2 text-xs text-text-muted">
                    <span className="min-w-0 flex-1">{permissionText(g)}</span>
                    <button type="button" className="underline" onClick={() => void change({ kind: "revoke", id: p.id, permission: g })}>{tr("pluginsPanel.remove")}</button>
                  </div>
                ))}
                {keys.bindings.filter((k) => k.plugin === p.id).map((k) => (
                  <p key={k.command} className="text-xs text-text-muted">{comboLabel(k.combo, isMac)} : {k.command}{" "}{tr("pluginsPanel.editable_as", { command: k.command })}</p>
                ))}
                {[...merged.problems.filter((x) => x.plugin === p.id).map((x) => x.message), ...keys.problems.filter((x) => x.startsWith(`${p.id}.`))].map((m) => <p key={m} className="text-xs text-danger">{m}</p>)}
              </div>
            ))}
          </div>
          {merged.themes.length > 0 && (
            <label className="flex items-center gap-3 text-[13px]">
              {tr("pluginsPanel.plugin_theme")}
              <select className="rounded-md border border-border bg-surface px-2 py-1" value={s.pluginTheme ?? ""} onChange={(e) => void updateSettings({ pluginTheme: e.target.value || null })}>
                <option value="">{tr("pluginsPanel.none")}</option>
                {merged.themes.map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}
              </select>
            </label>
          )}
        </>
      )}

      {tab === "browse" && (
        <>
          {indexes.length === 0 && <p className="text-xs text-text-muted">{tr("pluginsPanel.no_index_an_index_is")}</p>}
          {indexes.map((i) => (
            <div key={i.url} className="flex items-center gap-2 text-xs text-text-muted">
              <span className="selectable min-w-0 flex-1 truncate">{i.url}</span>
              <button type="button" className="underline" onClick={() => void saveIndexes(indexes.filter((x) => x.url !== i.url))}>{tr("pluginsPanel.remove")}</button>
            </div>
          ))}
          <div className="flex flex-wrap items-center gap-1.5">
            <input className={input} placeholder="https://…/index.json" aria-label={tr("pluginsPanel.index_address")} value={draft.url} onChange={(e) => setDraft({ ...draft, url: e.target.value })} />
            <input className={input} placeholder={tr("pluginsPanel.minisign_public_key")} aria-label={tr("pluginsPanel.index_public_key")} value={draft.key} onChange={(e) => setDraft({ ...draft, key: e.target.value })} />
            <Button size="sm" variant="secondary" disabled={!draft.url.trim() || !draft.key.trim()} onClick={() => void saveIndexes([...indexes.filter((x) => x.url !== draft.url.trim()), { url: draft.url.trim(), key: draft.key.trim() }]).then(() => setDraft({ url: "", key: "" }))}>{tr("pluginsPanel.add_index")}</Button>
            {indexes.length > 0 && <Button size="sm" variant="ghost" disabled={busy} onClick={refresh}>{tr("pluginsPanel.refresh")}</Button>}
          </div>
          {browse?.errors.map((e) => <p key={e} className="selectable text-xs text-danger">{e}</p>)}
          {browse?.updates.map(([index, u]) => (
            <div key={u.id} className="flex items-center gap-2 text-[13px]">
              <span className="min-w-0 flex-1">{u.id} : {u.from} → {u.to}{u.newPermissions.length > 0 && <span className="text-danger">{" "}{tr("pluginsPanel.asks_for_a_new_permission")}</span>}</span>
              <Button size="sm" onClick={() => void install({ kind: "index", index, id: u.id })}>{tr("pluginsPanel.update")}</Button>
            </div>
          ))}
          <div className="divide-y divide-border">
            {browse?.entries.map((e) => (
              <div key={`${e.index}/${e.id}`} className="flex items-center gap-2 py-2 text-[13px]">
                <span className="min-w-0 flex-1">{e.name} <span className="text-text-muted">{e.version} · {e.publisher}</span><br /><span className="text-xs text-text-muted">{e.description}</span></span>
                {e.installed ? <span className="text-xs text-text-muted">{tr("pluginsPanel.installed_2")}{e.installed})</span> : <Button size="sm" onClick={() => void install({ kind: "index", index: e.index, id: e.id })}>{tr("pluginsPanel.install_2")}</Button>}
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
