import { useCallback, useEffect, useState } from "react";
import { CircleArrowUp, FolderOpen, LoaderCircle, PackageMinus, PackagePlus, RotateCcw } from "lucide-react";
import { Button, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type LspModule } from "../lib/core";
import { serverId, stateLabel, useServers } from "../lsp/ServerStatus";
import { useWorkbench } from "../workbench/context";

const SOURCE: Record<LspModule["source"], string> = {
  bundled: "Version livrée",
  updated: "Mise à jour",
  system: "Système (PATH)",
  user: "Personnalisé (languages.toml)",
  missing: "Non installé",
};

const megabytes = (bytes: number) => `${new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 }).format(bytes / 1e6)} Mo`;

/** « Réglages › Modules »: the language servers and debug adapters shipped with the IDE (version, source, size, state
 * of their servers), « Mettre à jour » to the latest version, « Revenir à la version livrée », and « Installer » for
 * what the installer does not ship (codelldb). Nothing changes by itself. */
export function ModulesPanel() {
  const { windowLabel } = useWorkbench();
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
        confirmLabel: "Fermer",
        destructive: false,
      });
    }
    setBusy(null);
    await refresh();
  };

  const update = (m: LspModule) => void change(m.id, "Mise à jour…", core.lspUpdateModule, `Mise à jour de ${m.id} impossible`);
  const install = (m: LspModule) => void change(m.id, "Installation…", core.lspInstallModule, `Installation de ${m.id} impossible`);
  // Not shipped and not installed yet (codelldb): « Installer » gets the manifest's version, not the latest.
  const missing = (m: LspModule) => m.source === "missing";
  const reset = (m: LspModule) => void change(m.id, "Retour à la version livrée…", core.lspResetModule, "Retour à la version livrée impossible");
  // Not in the installer (codelldb): removing the installed version leaves nothing, so it says so.
  const uninstall = async (m: LspModule) => {
    const ok = await dialogs.confirm({ title: `Désinstaller ${m.id} ?`, body: m.id === "git" ? "Le git du système reste utilisé s’il y en a un ; sinon le panneau Git proposera de le réinstaller." : "Il faudra le réinstaller depuis cet onglet pour déboguer à nouveau.", confirmLabel: "Désinstaller" });
    if (ok === true) void change(m.id, "Désinstallation…", core.lspResetModule, `Désinstallation de ${m.id} impossible`);
  };
  const updateLabel = (m: LspModule) => (m.shipped ? "Mettre à jour" : "Réinstaller la version de l’IDE");
  const onRowMenu = (e: React.MouseEvent, m: LspModule) => {
    const items: MenuEntry[] = [
      missing(m)
        ? { type: "item", icon: PackagePlus, key: "install", label: "Installer", disabled: busy !== null, onSelect: () => install(m) }
        : { type: "item", icon: CircleArrowUp, key: "update", label: updateLabel(m), disabled: busy !== null, onSelect: () => update(m) },
    ];
    if (m.source === "updated") {
      items.push(m.shipped
        ? { type: "item", icon: RotateCcw, key: "reset", label: "Revenir à la version livrée", disabled: busy !== null, onSelect: () => reset(m) }
        : { type: "item", icon: PackageMinus, key: "uninstall", label: "Désinstaller", disabled: busy !== null, onSelect: () => void uninstall(m) });
    }
    // Installed in a folder of the IDE (shipped or updated): a module found on the PATH has none.
    if (m.size > 0) {
      items.push({
        type: "item", icon: FolderOpen, key: "dir", label: "Ouvrir le dossier du module",
        onSelect: () => void core.lspOpenModuleDir(m.id).catch((err) => dialogs.confirm({ title: "Ouverture du dossier impossible", body: String(err), confirmLabel: "Fermer", destructive: false })),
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
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Serveurs de langage et de débogage</h2>
      <p className="pb-2 text-xs text-text-muted">
        Livrés avec l’IDE. « Mettre à jour » installe la dernière version publiée dans le dossier des données de l’IDE ;
        elle remplace la version livrée jusqu’à « Revenir à la version livrée ». « Installer » télécharge un module
        que l’installateur ne contient pas (codelldb, pour déboguer Rust ; MinGit, quand aucun git n’est installé), toujours dans la version figée de l’IDE, vérifiée
        par son empreinte SHA-256 ; « Désinstaller » le retire.
      </p>
      {modules === null ? (
        <span className="py-3 text-xs text-text-muted">Chargement…</span>
      ) : (
        <div className="divide-y divide-border">
          {modules.map((m) => (
            <div key={m.id} className="flex flex-wrap items-center gap-x-6 gap-y-2 py-3" onContextMenu={(e) => onRowMenu(e, m)}>
              <div className="flex min-w-[min(220px,100%)] flex-1 flex-col gap-0.5">
                <span className="text-[13px]">
                  {m.id} <span className="font-mono text-[12px] text-text-muted">{m.version ?? "introuvable"}</span>
                </span>
                <span className="text-xs text-text-muted">{m.shipped || m.source !== "updated" ? SOURCE[m.source] : "Installé"}{m.size > 0 && ` · ${megabytes(m.size)}`}</span>
                <span className="truncate text-xs text-text-muted" title={running(m)}>Serveurs : {running(m)}</span>
              </div>
              {busy?.id === m.id ? (
                <span className="flex shrink-0 items-center gap-1.5 text-xs text-text-muted">
                  <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />{busy.label}
                </span>
              ) : (
                <span className="flex shrink-0 gap-2">
                  {m.source === "updated" && (m.shipped ? (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => reset(m)}>
                      Revenir à la version livrée
                    </Button>
                  ) : (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => void uninstall(m)}>
                      Désinstaller
                    </Button>
                  ))}
                  {missing(m) ? (
                    <Button size="sm" variant="secondary" disabled={busy !== null} onClick={() => install(m)}>
                      Installer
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
