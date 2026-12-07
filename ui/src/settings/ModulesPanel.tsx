import { useCallback, useEffect, useState } from "react";
import { CircleArrowUp, FolderOpen, LoaderCircle, PackageMinus, PackagePlus, RotateCcw } from "lucide-react";
import { Button, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type LspModule } from "../lib/core";
import { serverId, stateLabel, useServers } from "../lsp/ServerStatus";
import { tr, language } from "../lib/i18n.ts";

const SOURCE: Record<LspModule["source"], string> = {
  bundled: tr("modulesPanel.shipped_version"),
  updated: tr("modulesPanel.updated"),
  system: tr("modulesPanel.system_path"),
  user: tr("modulesPanel.custom_languages_toml"),
  missing: tr("modulesPanel.not_installed"),
};

const megabytes = (bytes: number) => tr("modulesPanel.mb", { value: new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(bytes / 1e6) });

/** « Réglages › Modules »: the language servers and debug adapters shipped with the IDE (version, source, size, state
 * of their servers), « Mettre à jour » to the latest version, « Revenir à la version livrée », and « Installer » for
 * what the installer does not ship (codelldb). Nothing changes by itself. */
export function ModulesPanel({ windowLabel }: { windowLabel: string }) {
  const dialogs = useDialogs();
  const { states } = useServers(windowLabel);
  const [modules, setModules] = useState<LspModule[] | null>(null);
  const [busy, setBusy] = useState<{ id: string; label: string } | null>(null);
  const menu = useContextMenu();
  const refresh = useCallback(() => core.lspModules().then(setModules, () => setModules([])), []);
  useEffect(() => void refresh(), [refresh]);

  const change = async (id: string, label: string, run: (id: string) => Promise<void>, failure: string) => {
    setBusy({ id, label });
    try {
      await run(id);
    } catch (e) {
      void dialogs.confirm({
        title: failure,
        body: <pre className="selectable max-h-60 overflow-auto whitespace-pre-wrap break-words font-mono text-[12px] text-text">{String(e)}</pre>,
        confirmLabel: tr("modulesPanel.close"),
        destructive: false,
      });
    }
    setBusy(null);
    await refresh();
  };

  const update = (m: LspModule) => void change(m.id, tr("modulesPanel.updating"), core.lspUpdateModule, tr("modulesPanel.cannot_update", { id: m.id }));
  const install = (m: LspModule) => void change(m.id, tr("modulesPanel.installing"), core.lspInstallModule, tr("modulesPanel.cannot_install", { id: m.id }));
  // Not shipped and not installed yet (codelldb): « Installer » gets the manifest's version, not the latest.
  const missing = (m: LspModule) => m.source === "missing";
  const reset = (m: LspModule) => void change(m.id, tr("modulesPanel.reverting_to_the_shipped_version"), core.lspResetModule, tr("modulesPanel.cannot_revert_to_the_shipped"));
  // Not in the installer (codelldb): removing the installed version leaves nothing, so it says so.
  const uninstall = async (m: LspModule) => {
    const ok = await dialogs.confirm({ title: tr("modulesPanel.uninstall", { id: m.id }), body: m.id === "git" ? tr("modulesPanel.the_system_git_is_still") : tr("modulesPanel.you_will_have_to_reinstall"), confirmLabel: tr("modulesPanel.uninstall_2") });
    if (ok === true) void change(m.id, tr("modulesPanel.uninstalling"), core.lspResetModule, tr("modulesPanel.cannot_uninstall", { id: m.id }));
  };
  const updateLabel = (m: LspModule) => (m.shipped ? tr("modulesPanel.update") : tr("modulesPanel.reinstall_the_ide_s_version"));
  const onRowMenu = (e: React.MouseEvent, m: LspModule) => {
    const items: MenuEntry[] = [
      missing(m)
        ? { type: "item", icon: PackagePlus, key: "install", label: tr("modulesPanel.install"), disabled: busy !== null, onSelect: () => install(m) }
        : { type: "item", icon: CircleArrowUp, key: "update", label: updateLabel(m), disabled: busy !== null, onSelect: () => update(m) },
    ];
    if (m.source === "updated") {
      items.push(m.shipped
        ? { type: "item", icon: RotateCcw, key: "reset", label: tr("modulesPanel.revert_to_the_shipped_version"), disabled: busy !== null, onSelect: () => reset(m) }
        : { type: "item", icon: PackageMinus, key: "uninstall", label: tr("modulesPanel.uninstall_2"), disabled: busy !== null, onSelect: () => void uninstall(m) });
    }
    // Installed in a folder of the IDE (shipped or updated): a module found on the PATH has none.
    if (m.size > 0) {
      items.push({
        type: "item", icon: FolderOpen, key: "dir", label: tr("modulesPanel.open_module_folder"),
        onSelect: () => void core.lspOpenModuleDir(m.id).catch((err) => dialogs.confirm({ title: tr("modulesPanel.cannot_open_the_folder"), body: String(err), confirmLabel: tr("modulesPanel.close"), destructive: false })),
      });
    }
    menu.open(e, items);
  };

  // The running servers of a module, with their state.
  const running = (m: LspModule) =>
    m.servers.map((s) => {
      const keys = [...states].filter(([k]) => serverId(k) === s);
      return keys.length ? `${s} (${keys.map(([, st]) => stateLabel(st)).join(", ")})` : s;
    }).join(" · ");

  return (
    <div className="flex flex-col">
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("modulesPanel.language_and_debug_servers")}</h2>
      <p className="pb-2 text-xs text-text-muted">
        {tr("modulesPanel.shipped_with_the_ide_update")}
      </p>
      {modules === null ? (
        <span className="py-3 text-xs text-text-muted">{tr("modulesPanel.loading")}</span>
      ) : (
        <div className="divide-y divide-border">
          {modules.map((m) => (
            <div key={m.id} className="flex flex-wrap items-center gap-x-6 gap-y-2 py-3" onContextMenu={(e) => onRowMenu(e, m)}>
              <div className="flex min-w-[min(220px,100%)] flex-1 flex-col gap-0.5">
                <span className="text-[13px]">
                  {m.id} <span className="font-mono text-[12px] text-text-muted">{m.version ?? tr("modulesPanel.not_found")}</span>
                </span>
                <span className="text-xs text-text-muted">{m.shipped || m.source !== "updated" ? SOURCE[m.source] : tr("modulesPanel.installed")}{m.size > 0 && ` · ${megabytes(m.size)}`}</span>
                <span className="truncate text-xs text-text-muted" title={running(m)}>{tr("modulesPanel.servers")}{" "}{running(m)}</span>
              </div>
              {busy?.id === m.id ? (
                <span className="flex shrink-0 items-center gap-1.5 text-xs text-text-muted">
                  <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />{busy.label}
                </span>
              ) : (
                <span className="flex shrink-0 gap-2">
                  {m.source === "updated" && (m.shipped ? (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => reset(m)}>
                      {tr("modulesPanel.revert_to_the_shipped_version")}
                    </Button>
                  ) : (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => void uninstall(m)}>
                      {tr("modulesPanel.uninstall_2")}
                    </Button>
                  ))}
                  {missing(m) ? (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => install(m)}>
                      {tr("modulesPanel.install")}
                    </Button>
                  ) : (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => update(m)}>
                      {updateLabel(m)}
                    </Button>
                  )}
                </span>
              )}
            </div>
          ))}
        </div>
      )}
      {menu.element}
    </div>
  );
}
