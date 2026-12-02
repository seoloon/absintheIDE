import { useCallback, useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ChevronRight, File, FilePlus, Folder, FolderPlus, ListCollapse } from "lucide-react";
import { IconButton, ListRow, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore, type DirEntry, type WorkspaceInfo } from "../lib/core";
import { baseName, joinPath, parentPath } from "../lib/paths";
import { fileType } from "../lib/fileType";
import { useWorkbench } from "../workbench/context";

interface DirState { entries: DirEntry[]; error?: string }

/** Lazy project tree: a folder is read only when it is expanded. Rows are cscl-ui `ListRow`s. */
export function FileTree(_: IDockviewPanelProps) {
  const { workspace, windowLabel, openFile } = useWorkbench();
  const [dirs, setDirs] = useState<Record<string, DirState>>({});
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set([workspace.root]));
  const [selected, setSelected] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const menu = useContextMenu();
  const dialogs = useDialogs();

  const load = useCallback(async (dir: string) => {
    try {
      const entries = await core.listDir(workspace.id, dir);
      setDirs((d) => ({ ...d, [dir]: { entries } }));
    } catch (e) {
      setDirs((d) => ({ ...d, [dir]: { entries: [], error: String(e) } }));
    }
  }, [workspace.id]);

  useEffect(() => void load(workspace.root), [load, workspace.root]);

  // External changes (Task 8 watcher): reload the expanded folders that contain changed paths.
  useEffect(() => {
    const off = onCore(windowLabel, (e) => {
      if (e.type !== "fsChanged" || e.workspace !== workspace.id) return;
      const parents = new Set(e.paths.map(parentPath));
      setExpanded((ex) => {
        parents.forEach((p) => ex.has(p) && void load(p));
        return ex;
      });
    });
    return () => void off.then((f) => f());
  }, [load, windowLabel, workspace.id]);

  const toggle = (dir: string) => {
    setExpanded((ex) => {
      const next = new Set(ex);
      if (next.has(dir)) next.delete(dir);
      else {
        next.add(dir);
        if (!dirs[dir]) void load(dir);
      }
      return next;
    });
  };

  const run = async (op: () => Promise<void>, reload: string) => {
    try { await op(); } catch (e) { await dialogs.confirm({ title: "Opération impossible", body: String(e), confirmLabel: "Fermer", destructive: false }); }
    await load(reload);
  };

  const createIn = (dir: string, kind: "file" | "dir") => async () => {
      const name = await dialogs.prompt({ title: kind === "file" ? "Nouveau fichier" : "Nouveau dossier", label: "Nom", confirmLabel: "Créer" });
      if (!name) return;
      const target = joinPath(dir, name);
      await run(() => (kind === "file" ? core.createFile(workspace.id, target) : core.createDir(workspace.id, target)), dir);
      setExpanded((ex) => new Set(ex).add(dir));
      if (kind === "file") openFile(target);
  };

  const onRowMenu = (e: React.MouseEvent, path: string, isDir: boolean) => {
    e.preventDefault();
    setSelected(path);
    const dir = isDir ? path : parentPath(path);
    const create = (kind: "file" | "dir") => createIn(dir, kind);
    const items: MenuEntry[] = [
      { type: "item", key: "nf", label: "Nouveau fichier…", onSelect: create("file") },
      { type: "item", key: "nd", label: "Nouveau dossier…", onSelect: create("dir") },
    ];
    if (path !== workspace.root) {
      items.push(
        { type: "separator", key: "s" },
        { type: "item", key: "rn", label: "Renommer", onSelect: () => setRenaming(path) },
        {
          type: "item", key: "rm", label: "Mettre à la corbeille", danger: true,
          onSelect: async () => {
            const ok = await dialogs.confirm({ title: `Mettre « ${baseName(path)} » à la corbeille ?`, body: isDir ? "Le dossier et tout son contenu." : undefined, confirmLabel: "Mettre à la corbeille" });
            if (ok === true) await run(() => core.deletePath(workspace.id, path), parentPath(path));
          },
        },
      );
    }
    menu.open({ clientX: e.clientX, clientY: e.clientY, preventDefault() {} }, items);
  };

  const rows: React.ReactNode[] = [];
  const walk = (dir: string, depth: number) => {
    const state = dirs[dir];
    if (state?.error) rows.push(<div key={`${dir}!`} className="px-2 py-1 text-xs text-danger" style={{ paddingLeft: depth * 14 + 8 }}>{state.error}</div>);
    for (const e of state?.entries ?? []) {
      const path = joinPath(dir, e.name);
      const open = e.isDir && expanded.has(path);
      rows.push(
        <ListRow
          key={path}
          selected={selected === path}
          renaming={renaming === path}
          renameValue={e.name}
          onRenameSubmit={(name) => {
            setRenaming(null);
            if (name && name !== e.name) void run(() => core.renamePath(workspace.id, path, joinPath(dir, name)), dir);
          }}
          onRenameCancel={() => setRenaming(null)}
          onClick={() => {
            setSelected(path);
            if (e.isDir) toggle(path);
            else openFile(path);
          }}
          onContextMenu={(ev) => onRowMenu(ev, path, e.isDir)}
          className="h-[26px]"
          style={{ paddingLeft: depth * 14 + 8 }}
        >
          <span className={`flex min-w-0 items-center gap-1.5 text-[12.5px] ${e.name.startsWith(".") ? "opacity-50" : ""}`}>
            {e.isDir ? <ChevronRight size={12} strokeWidth={1.75} className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`} /> : <span className="w-3 shrink-0" />}
            {e.isDir ? (
              <Folder size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            ) : fileType(e.name) ? (
              <span className="w-[14px] shrink-0 text-center font-mono text-[10px] font-semibold" style={{ color: fileType(e.name)!.color }}>{fileType(e.name)!.label}</span>
            ) : (
              <File size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
            )}
            <span className="truncate">{e.name}</span>
          </span>
        </ListRow>,
      );
      if (open) walk(path, depth + 1);
    }
  };
  walk(workspace.root, 0);

  return (
    <div className="flex h-full flex-col bg-surface">
      <div className="flex h-9 shrink-0 items-center gap-1 pl-3.5 pr-2 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate" title={workspace.root}>{workspace.name}</span>
        <IconButton aria-label="Nouveau fichier" size="sm" variant="ghost" onClick={createIn(workspace.root, "file")}><FilePlus size={14} strokeWidth={1.75} /></IconButton>
        <IconButton aria-label="Nouveau dossier" size="sm" variant="ghost" onClick={createIn(workspace.root, "dir")}><FolderPlus size={14} strokeWidth={1.75} /></IconButton>
        <IconButton aria-label="Tout replier" size="sm" variant="ghost" onClick={() => setExpanded(new Set([workspace.root]))}><ListCollapse size={14} strokeWidth={1.75} /></IconButton>
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-1.5 pb-2" onContextMenu={(e) => e.target === e.currentTarget && onRowMenu(e, workspace.root, true)}>
        {rows}
      </div>
      {menu.element}
    </div>
  );
}

export type { WorkspaceInfo };
