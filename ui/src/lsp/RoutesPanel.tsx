import type { IDockviewPanelProps } from "dockview-react";
import { useCallback, useEffect, useState } from "react";
import { Copy, FileText, FolderOpen, ListTree, RefreshCw } from "lucide-react";
import { IconButton, useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { copyText, useFail } from "../lib/clipboard";
import { core, onCore, revealLabel, type NextApp, type NextRoute } from "../lib/core";
import { fileType } from "../lib/fileType";
import { baseName, relativePath } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { PanelHeading } from "../dock/PanelHeading";
import { tr } from "../lib/i18n.ts";

/** « Routes » (left panel): the pages of the project's Next.js apps (`app/**\/page.tsx`, `pages/**`), by URL;
 * a click opens the page's file. Follows the project's files as they change. */
export function RoutesPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace, openFile, revealFile } = useWorkbench();
  const [apps, setApps] = useState<NextApp[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const menu = useContextMenu();
  const fail = useFail();
  const root = workspace.root;

  const load = useCallback(() => core.nextRoutes(windowLabel).then((a) => { setApps(a); setError(null); }, (e) => setError(String(e))), [windowLabel]);
  useEffect(() => {
    void load();
    // Pages added, renamed or deleted: read again once the burst of changes is over.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onCore(windowLabel, (e) => {
      if (e.type !== "fsChanged" || e.workspace !== workspace.id) return;
      clearTimeout(timer);
      timer = setTimeout(() => void load(), 300);
    });
    return () => { clearTimeout(timer); void off.then((f) => f()); };
  }, [load, windowLabel, workspace.id]);

  const copy = (text: string) => void copyText(text, fail);
  const all = (apps ?? []).flatMap((a) => a.routes);
  const panelItems: MenuEntry[] = [
    { type: "item", icon: RefreshCw, key: "refresh", label: tr("routesPanel.refresh"), onSelect: () => void load() },
    { type: "item", icon: Copy, key: "urls", label: tr("routesPanel.copy_all_urls"), disabled: !all.length, onSelect: () => copy(all.map((r) => r.url).join("\n")) },
  ];
  const onRouteMenu = (e: React.MouseEvent, r: NextRoute) => menu.open(e, [
    { type: "item", icon: FileText, key: "open", label: tr("routesPanel.open"), onSelect: () => openFile(r.file) },
    { type: "separator", key: "s1" },
    { type: "item", icon: Copy, key: "url", label: tr("routesPanel.copy_url"), onSelect: () => copy(r.url) },
    { type: "item", icon: Copy, key: "path", label: tr("routesPanel.copy_path"), onSelect: () => copy(r.file) },
    { type: "item", icon: Copy, key: "rel", label: tr("routesPanel.copy_relative_path"), onSelect: () => copy(relativePath(r.file, root)) },
    { type: "separator", key: "s2" },
    { type: "item", icon: ListTree, key: "tree", label: tr("routesPanel.reveal_in_the_ide_explorer"), onSelect: () => revealFile(r.file) },
    { type: "item", icon: FolderOpen, key: "os", label: revealLabel, onSelect: () => void core.revealPath(workspace.id, r.file).catch(fail) },
    { type: "separator", key: "s3" },
    ...panelItems,
  ]);

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">Routes</span>
        <Tooltip label={tr("routesPanel.refresh")} side="bottom">
          <IconButton aria-label={tr("routesPanel.refresh")} size="sm" variant="ghost" onClick={() => void load()}><RefreshCw size={16} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </PanelHeading>
      <div
        role="list"
        aria-label={tr("routesPanel.next_js_routes")}
        className="min-h-0 flex-1 overflow-auto px-2 pb-2"
        onContextMenu={(e) => { if (e.target === e.currentTarget) menu.open(e, panelItems); }}
      >
        {error && <p className="px-2 py-1 text-xs text-danger">{error}</p>}
        {apps && !apps.length && (
          <p className="px-2 py-1 text-[12.5px] text-text-muted">{tr("routesPanel.no_next_js_application_in")}</p>
        )}
        {apps?.map((app) => (
          <div key={app.dir} role="group" aria-label={relativePath(app.dir, root) || workspace.name}>
            {/* The app's folder when it is not the project itself (a monorepo's apps/web). */}
            {(apps.length > 1 || app.dir !== root) && (
              <div className="flex h-[var(--absinthe-row)] items-center px-2 text-[12.5px] font-semibold" onContextMenu={(e) => menu.open(e, panelItems)}>
                {relativePath(app.dir, root) || workspace.name}
              </div>
            )}
            {!app.routes.length && <p className="px-2 py-1 text-[12.5px] text-text-muted">{tr("routesPanel.no_page_app_page_tsx")}</p>}
            {app.routes.map((r) => {
              const type = fileType(baseName(r.file));
              return (
                <button
                  key={r.file}
                  type="button"
                  role="listitem"
                  title={relativePath(r.file, root)}
                  onClick={() => openFile(r.file)}
                  onContextMenu={(e) => onRouteMenu(e, r)}
                  className="flex h-[var(--absinthe-row)] w-full items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-left text-[12.5px] hover:bg-surface-hover"
                >
                  <span className="w-3.5 shrink-0 text-center font-mono text-[10px] font-semibold" style={{ color: type?.color }}>{type?.label}</span>
                  <span className="shrink-0 font-mono text-[12px]">{r.url}</span>
                  <span className="min-w-0 truncate text-[11.5px] text-text-muted">{relativePath(r.file, app.dir)}</span>
                </button>
              );
            })}
          </div>
        ))}
      </div>
      {menu.element}
    </div>
  );
}
