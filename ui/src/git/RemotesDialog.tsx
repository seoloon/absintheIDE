import { useEffect, useState } from "react";
import { AppModal } from "../lib/AppModal";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, useContextMenu, useDialogs } from "@coresys/cscl-ui";
import { core, type GitRemote } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { forgeName } from "./history";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { useGit } from "./gitStore";
import { Copy, Download, ExternalLink, Link, Pencil, Trash2 } from "lucide-react";
import { tr } from "../lib/i18n.ts";

const action = "whitespace-nowrap rounded-md px-1.5 py-0.5 text-[12px] text-text-muted hover:bg-surface-hover hover:text-text disabled:opacity-50";

/** « Remotes… »: each remote with its URLs (never a password), Fetch, Renommer, Changer l'URL, Supprimer (confirmed,
 * naming what is forgotten); « Ajouter un remote ». */
export function RemotesDialog({ onClose }: { onClose: () => void }) {
  const { windowLabel } = useWorkbench();
  const { done, running } = useGit();
  const dialogs = useDialogs();
  const run = useRunOp();
  const menu = useContextMenu();
  const fail = useFail();
  const [remotes, setRemotes] = useState<GitRemote[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Read again when a write ends (an added, renamed or removed remote).
  useEffect(() => void core.gitRemotes(windowLabel).then(setRemotes, (e) => setError(String(e))), [done, windowLabel]);

  const add = async () => {
    const name = await dialogs.prompt({ title: tr("remotesDialog.add_a_remote"), label: tr("remotesDialog.name"), initialValue: remotes?.length ? "" : "origin", confirmLabel: tr("remotesDialog.next") });
    const url = name && (await dialogs.prompt({ title: tr("remotesDialog.url_of", { name }), label: "URL", confirmLabel: tr("remotesDialog.add") }));
    if (name && url) void run({ kind: "addRemote", name, url });
  };
  const rename = async (r: GitRemote) => {
    const to = await dialogs.prompt({ title: tr("remotesDialog.rename_remote", { name: r.name }), label: tr("remotesDialog.new_name"), initialValue: r.name, confirmLabel: tr("remotesDialog.rename") });
    if (to && to !== r.name) void run({ kind: "renameRemote", from: r.name, to });
  };
  const setUrl = async (r: GitRemote) => {
    // The URL shown has no credentials (`•••@`): never written back as a user name, nor the old one carried over.
    const shown = r.fetchUrl.replace("://•••@", "://");
    const url = await dialogs.prompt({ title: tr("remotesDialog.url_of_2", { name: r.name }), label: "URL", initialValue: shown, confirmLabel: tr("remotesDialog.change_url") });
    if (url && url !== shown) void run({ kind: "setRemoteUrl", name: r.name, url });
  };
  const fetch = (r: GitRemote) => void run({ kind: "fetch", remote: r.name, prune: false });
  const remove = (r: GitRemote) => void run({ kind: "removeRemote", name: r.name });
  const rowMenu = (e: React.MouseEvent, r: GitRemote) => {
    e.preventDefault();
    e.stopPropagation();
    menu.open(e, [
      { type: "item", icon: Download, key: "fetch", label: "Fetch", disabled: running > 0, onSelect: () => fetch(r) },
      { type: "item", icon: Pencil, key: "rename", label: tr("remotesDialog.rename_2"), onSelect: () => void rename(r) },
      { type: "item", icon: Link, key: "url", label: tr("remotesDialog.change_url_2"), onSelect: () => void setUrl(r) },
      { type: "item", icon: Copy, key: "copy", label: tr("remotesDialog.copy_url"), onSelect: () => void copyText(r.fetchUrl, fail) },
      { type: "item", icon: ExternalLink, key: "web", label: tr("remotesDialog.open_on", { value: r.web ? forgeName(r.web) : "GitHub" }), disabled: !r.web, onSelect: () => r.web && void openUrl(r.web).catch(fail) },
      { type: "separator", key: "s" },
      { type: "item", icon: Trash2, key: "remove", label: tr("remotesDialog.delete"), danger: true, onSelect: () => remove(r) },
    ]);
  };

  return (
    <AppModal onClose={onClose} labelledBy="remotes-title">
      <div className="flex max-h-[80vh] w-[560px] max-w-full flex-col gap-3 p-6">
        <h1 id="remotes-title" className="text-base font-semibold">Remotes</h1>
        <div className="min-h-0 flex-1 overflow-auto">
          {error && <p className="selectable text-[12px] text-danger">{error}</p>}
          {remotes?.length === 0 && <p className="text-[12.5px] text-text-muted">{tr("remotesDialog.no_remote")}</p>}
          {remotes?.map((r) => (
            <div key={r.name} onContextMenu={(e) => rowMenu(e, r)} className="flex flex-col gap-1 border-b border-border py-2.5 last:border-b-0">
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span className="text-[13px] font-medium">{r.name}</span>
                <span className="flex-1" />
                <button type="button" className={action} disabled={running > 0} onClick={() => fetch(r)}>Fetch</button>
                <button type="button" className={action} onClick={() => void rename(r)}>{tr("remotesDialog.rename_2")}</button>
                <button type="button" className={action} onClick={() => void setUrl(r)}>{tr("remotesDialog.change_url_2")}</button>
                <button type="button" className={`${action} hover:text-danger`} onClick={() => remove(r)}>{tr("remotesDialog.delete")}</button>
              </div>
              <span className="selectable break-all font-mono text-[11.5px] text-text-muted">{r.fetchUrl}</span>
              {r.pushUrl && r.pushUrl !== r.fetchUrl && <span className="selectable break-all font-mono text-[11.5px] text-text-muted">{tr("remotesDialog.push")}{" "}{r.pushUrl}</span>}
            </div>
          ))}
        </div>
        <div className="flex justify-between gap-2">
          <Button variant="secondary" onClick={() => void add()}>{tr("remotesDialog.add_a_remote_2")}</Button>
          <Button variant="secondary" onClick={onClose}>{tr("remotesDialog.close")}</Button>
        </div>
      </div>
      {menu.element}
    </AppModal>
  );
}
