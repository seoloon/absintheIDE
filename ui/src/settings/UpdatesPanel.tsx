import { Button, Switch, useDialogs } from "@coresys/cscl-ui";
import { MarkdownText } from "@coresys/cscl-ui/markdown";
import { useState, useSyncExternalStore } from "react";
import { Segmented } from "../lib/Segmented";
import { settings, subscribeSettings, updateSettings, type UpdateChannel } from "../lib/settings";
import { updateCore, useUpdate } from "../update/updateStore";

const megabytes = (bytes: number) => `${new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 1 }).format(bytes / 1e6)} Mo`;

/** « Installer et redémarrer » for the downloaded version: asks first when closing would lose something. */
export function useInstallUpdate() {
  const dialogs = useDialogs();
  return async () => {
    try {
      const risk = await updateCore.install(false);
      if (risk.length === 0) return;
      const ok = await dialogs.confirm({
        title: "Redémarrer pour mettre à jour ?",
        body: <ul className="list-disc pl-5 text-[13px]">{risk.map((r) => <li key={r}>{r}</li>)}</ul>,
        confirmLabel: "Redémarrer quand même",
      });
      if (ok === true) await updateCore.install(true);
    } catch (e) {
      void dialogs.confirm({ title: "Installation impossible", body: String(e), confirmLabel: "Fermer", destructive: false });
    }
  };
}

/** « Réglages › Mises à jour »: version, channel, automatic check, release notes, and the three steps (check, download,
 * install). Nothing is downloaded without a click. */
export function UpdatesPanel() {
  const u = useUpdate();
  const s = useSyncExternalStore(subscribeSettings, settings);
  const install = useInstallUpdate();
  const [later, setLater] = useState(false);
  const busy = u?.kind === "checking" || u?.kind === "downloading" || u?.kind === "installing";
  const last = u?.lastCheck ? new Date(u.lastCheck * 1000).toLocaleString("fr-FR") : "jamais";
  return (
    <div className="flex flex-col">
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Absinthe</h2>
      <div className="divide-y divide-border">
        <Row label={`Version ${u?.current ?? "…"}`} hint={`Éditeur : Seoloon · dernière vérification : ${last}`}>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => void updateCore.check().catch(() => {})}>Rechercher maintenant</Button>
        </Row>
        <Row label="Canal" hint="« Bêta » reçoit aussi les versions d’essai. Repasser en Stable ne rétrograde pas.">
          <Segmented<UpdateChannel>
            ariaLabel="Canal"
            value={s.updateChannel}
            onChange={(updateChannel) => void updateSettings({ updateChannel })}
            options={[{ value: "stable", label: "Stable" }, { value: "beta", label: "Bêta" }]}
          />
        </Row>
        <Row label="Rechercher automatiquement" hint="Une fois par jour, 60 s après le démarrage au plus tôt. C’est le seul accès réseau automatique de l’IDE.">
          <Switch label="Rechercher automatiquement" checked={s.updateAutoCheck} onChange={(updateAutoCheck) => void updateSettings({ updateAutoCheck })} />
        </Row>
      </div>
      <div className="pt-5">
        {u?.kind === "checking" && <p className="text-xs text-text-muted">Recherche en cours…</p>}
        {u?.kind === "idle" && <p className="text-xs text-text-muted">Absinthe est à jour.</p>}
        {u?.kind === "error" && (
          <p className="selectable text-xs text-danger">
            Échec : {u.message}{" "}
            <button type="button" className="underline" onClick={() => void updateCore.check().catch(() => {})}>Réessayer</button>
          </p>
        )}
        {u?.kind === "incomplete" && (
          <div className="flex flex-col gap-2">
            <p className="text-[13px]">La mise à jour vers {u.version} n’a pas abouti. Vos données n’ont pas été touchées.</p>
            <div><Button size="sm" onClick={() => void updateCore.check().then(updateCore.download).then(install).catch(() => {})}>Relancer l’installation</Button></div>
          </div>
        )}
        {(u?.kind === "available" || u?.kind === "downloading" || u?.kind === "ready") && (
          <div className="flex flex-col gap-3">
            <p className="text-[13px]">Version {u.version} disponible.</p>
            {u.kind === "available" && u.notes && <div className="selectable max-h-72 overflow-auto rounded-lg border border-border p-3 text-[12.5px]"><MarkdownText text={u.notes} /></div>}
            {u.kind === "downloading" && <p className="text-xs text-text-muted">Téléchargement… {megabytes(u.done)}{u.total ? ` sur ${megabytes(u.total)}` : ""}</p>}
            <div>
              {u.kind === "available" && <Button size="sm" onClick={() => void updateCore.download().catch(() => {})}>Télécharger</Button>}
              {u.kind === "ready" && (
                <span className="flex flex-wrap items-center gap-1.5">
                  <Button size="sm" onClick={() => void install()}>Redémarrer pour mettre à jour</Button>
                  <Button size="sm" variant="secondary" disabled={later} onClick={() => void updateCore.atNextStart().then(() => setLater(true), () => {})}>Au prochain démarrage</Button>
                  {later && <span className="text-xs text-text-muted">Sera installée au prochain lancement.</span>}
                </span>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2 py-3">
      <div className="flex min-w-[min(220px,100%)] flex-1 flex-col gap-0.5">
        <span className="text-[13px]">{label}</span>
        {hint && <span className="text-xs text-text-muted">{hint}</span>}
      </div>
      <div className="max-w-full [&>*]:max-w-full">{children}</div>
    </div>
  );
}
