import { open } from "@tauri-apps/plugin-dialog";
import { Button, useContextMenu } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { useProject } from "../project/projectStore";
import { CircleMinus, Copy } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** « Sécurité »: the trusted folders (conception phase 3 §12). A project in one of them, or under one, runs its code
 * (language servers, build scripts, tasks, debugging, Git hooks); any other opens in restricted mode. */
export function SecurityPanel() {
  const { trust } = useProject();
  const fail = useFail();
  const menu = useContextMenu();
  const remove = (path: string) => void core.projectTrustRevoke(path).catch(fail);
  const add = async () => {
    const folder = await open({ directory: true, multiple: false });
    if (folder) await core.projectTrustGrant(folder).catch(fail);
  };
  return (
    <div className="flex flex-col">
      <h2 className="pb-1 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">{tr("securityPanel.trusted_folders")}</h2>
      <p className="pb-2 text-xs text-text-muted">
        {tr("securityPanel.a_project_in_these_folders")}
      </p>
      {trust === null ? (
        <span className="py-3 text-xs text-text-muted">{tr("securityPanel.loading")}</span>
      ) : (
        <div className="divide-y divide-border">
          {trust.list.length === 0 && <span className="block py-3 text-xs text-text-muted">{tr("securityPanel.no_trusted_folder")}</span>}
          {trust.list.map((p) => (
            <div
              key={p}
              className="flex items-center gap-6 py-2"
              onContextMenu={(e) => menu.open(e, [
                { type: "item", icon: CircleMinus, key: "remove", label: tr("securityPanel.remove"), onSelect: () => remove(p) },
                { type: "item", icon: Copy, key: "copy", label: tr("securityPanel.copy_path"), onSelect: () => void copyText(p, fail) },
              ])}
            >
              <span className="selectable min-w-0 flex-1 truncate font-mono text-[12px]" title={p}>{p}</span>
              <Button size="sm" variant="secondary" onClick={() => remove(p)}>{tr("securityPanel.remove")}</Button>
            </div>
          ))}
        </div>
      )}
      <div className="pt-3">
        <Button size="sm" variant="secondary" onClick={() => void add()}>{tr("securityPanel.add_a_folder")}</Button>
      </div>
      {menu.element}
    </div>
  );
}
