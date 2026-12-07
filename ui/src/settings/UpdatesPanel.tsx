import { Button, Switch, useDialogs } from "@coresys/cscl-ui";
import { MarkdownText } from "@coresys/cscl-ui/markdown";
import { useState, useSyncExternalStore } from "react";
import { Segmented } from "../lib/Segmented";
import { settings, subscribeSettings, updateSettings, type UpdateChannel } from "../lib/settings";
import { updateCore, useUpdate } from "../update/updateStore";
import { tr, language } from "../lib/i18n.ts";

const megabytes = (bytes: number) => tr("updatesPanel.mb", { value: new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(bytes / 1e6) });

/** « Installer et redémarrer » for the downloaded version: asks first when closing would lose something. */
export function useInstallUpdate() {
  const dialogs = useDialogs();
  return async () => {
    try {
      const risk = await updateCore.install(false);
      if (risk.length === 0) return;
      const ok = await dialogs.confirm({
        title: tr("updatesPanel.restart_to_update"),
        body: <ul className="list-disc pl-5 text-[13px]">{risk.map((r) => <li key={r}>{r}</li>)}</ul>,
        confirmLabel: tr("updatesPanel.restart_anyway"),
      });
      if (ok === true) await updateCore.install(true);
    } catch (e) {
      void dialogs.confirm({ title: tr("updatesPanel.installation_failed"), body: String(e), confirmLabel: tr("updatesPanel.close"), destructive: false });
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
  const last = u?.lastCheck ? new Date(u.lastCheck * 1000).toLocaleString(language) : tr("updatesPanel.never");
  return (
    <div className="flex flex-col">
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">Absinthe</h2>
      <div className="divide-y divide-border">
        <Row label={`Version ${u?.current ?? "…"}`} hint={tr("updatesPanel.publisher_seoloon_last_check", { last })}>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => void updateCore.check().catch(() => {})}>{tr("updatesPanel.check_now")}</Button>
        </Row>
        <Row label={tr("updatesPanel.channel")} hint={tr("updatesPanel.beta_also_receives_trial_versions")}>
          <Segmented<UpdateChannel>
            ariaLabel={tr("updatesPanel.channel")}
            value={s.updateChannel}
            onChange={(updateChannel) => void updateSettings({ updateChannel })}
            options={[{ value: "stable", label: "Stable" }, { value: "beta", label: tr("updatesPanel.beta") }]}
          />
        </Row>
        <Row label={tr("updatesPanel.check_automatically")} hint={tr("updatesPanel.once_a_day_60_s")}>
          <Switch label={tr("updatesPanel.check_automatically")} checked={s.updateAutoCheck} onChange={(updateAutoCheck) => void updateSettings({ updateAutoCheck })} />
        </Row>
      </div>
      <div className="pt-5">
        {u?.kind === "checking" && <p className="text-xs text-text-muted">{tr("updatesPanel.checking")}</p>}
        {u?.kind === "idle" && <p className="text-xs text-text-muted">{tr("updatesPanel.absinthe_is_up_to_date")}</p>}
        {u?.kind === "error" && (
          <p className="selectable text-xs text-danger">
            {tr("updatesPanel.failed")}{" "}{u.message}{" "}
            <button type="button" className="underline" onClick={() => void updateCore.check().catch(() => {})}>{tr("updatesPanel.retry")}</button>
          </p>
        )}
        {u?.kind === "incomplete" && (
          <div className="flex flex-col gap-2">
            <p className="text-[13px]">{tr("updatesPanel.the_update_to")}{" "}{u.version}{" "}{tr("updatesPanel.did_not_complete_your_data")}</p>
            <div><Button size="sm" onClick={() => void updateCore.check().then(updateCore.download).then(install).catch(() => {})}>{tr("updatesPanel.run_the_installation_again")}</Button></div>
          </div>
        )}
        {(u?.kind === "available" || u?.kind === "downloading" || u?.kind === "ready") && (
          <div className="flex flex-col gap-3">
            <p className="text-[13px]">{tr("updatesPanel.version")}{" "}{u.version}{" "}{tr("updatesPanel.available")}</p>
            {u.kind === "available" && u.notes && <div className="selectable max-h-72 overflow-auto rounded-lg border border-border p-3 text-[12.5px]"><MarkdownText text={u.notes} /></div>}
            {u.kind === "downloading" && <p className="text-xs text-text-muted">{tr("updatesPanel.downloading")}{" "}{megabytes(u.done)}{u.total ? tr("updatesPanel.of", { value: megabytes(u.total) }) : ""}</p>}
            <div>
              {u.kind === "available" && <Button size="sm" onClick={() => void updateCore.download().catch(() => {})}>{tr("updatesPanel.download")}</Button>}
              {u.kind === "ready" && (
                <span className="flex flex-wrap items-center gap-1.5">
                  <Button size="sm" onClick={() => void install()}>{tr("updatesPanel.restart_to_update_2")}</Button>
                  <Button size="sm" variant="secondary" disabled={later} onClick={() => void updateCore.atNextStart().then(() => setLater(true), () => {})}>{tr("updatesPanel.at_next_start")}</Button>
                  {later && <span className="text-xs text-text-muted">{tr("updatesPanel.will_be_installed_at_the")}</span>}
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
