import { useCallback, useEffect, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ChevronRight, ChevronsDownUp, File, FilePlus, Folder } from "lucide-react";
import { IconButton, InlineRenameInput, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore, type DirEntry } from "../lib/core";
import { baseName, joinPath, parentPath } from "../lib/paths";
import { fileType } from "../lib/fileType";
import { useWorkbench } from "../workbench/context";

interface DirState { entries: DirEntry[]; error?: string }

/** Project explorer (design jet-01: « EXPLORATEUR » header, project root row, rounded selection).
 * Lazy: a folder is read only when it is expanded. */
export function FileTree(_: IDockviewPanelProps) {
  const { workspace, windowLabel, openFile } = useWorkbench();
  const root = workspace.root;
  const [dirs, setDirs] = useState<Record<string, DirState>>({});
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set([root]));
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

  useEffect(() => void load(root), [load, root]);

  // External changes (watcher): reload the expanded folders that contain changed paths.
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
    e.stopPropagation();
    setSelected(path);
    const dir = isDir ? path : parentPath(path);
    const items: MenuEntry[] = [
      { type: "item", key: "nf", label: "Nouveau fichier…", onSelect: createIn(dir, "file") },
      { type: "item", key: "nd", label: "Nouveau dossier…", onSelect: createIn(dir, "dir") },
    ];
    if (path !== root) {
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

  const row = (path: string, name: string, isDir: boolean, depth: number, bold = false) => {
    const open = isDir && expanded.has(path);
    const type = isDir ? null : fileType(name);
    const on = selected === path;
    return (
      <div
        key={path}
        role="treeitem"
        aria-expanded={isDir ? open : undefined}
        aria-selected={on}
        tabIndex={-1}
        onClick={() => {
          setSelected(path);
          if (isDir) toggle(path);
          else openFile(path);
        }}
        onContextMenu={(ev) => onRowMenu(ev, path, isDir)}
        className={`flex h-[var(--absinthe-row)] cursor-default items-center gap-1.5 whitespace-nowrap rounded-[6px] pr-2.5 text-[12.5px] ${on ? "bg-accent-muted" : "hover:bg-surface-hover"} ${name.startsWith(".") ? "text-text-muted" : ""}`}
        style={{ paddingLeft: depth * 14 + 8 }}
      >
        {isDir ? (
          <ChevronRight size={14} strokeWidth={1.75} className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`} />
        ) : (
          <span className="w-3.5 shrink-0" />
        )}
        {bold ? null : isDir ? (
          <Folder size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
        ) : type ? (
          <span className="w-3.5 shrink-0 text-center font-mono text-[10px] font-semibold" style={{ color: type.color }}>{type.label}</span>
        ) : (
          <File size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
        )}
        {renaming === path ? (
          <InlineRenameInput
            initialValue={name}
            onSubmit={(next) => {
              setRenaming(null);
              if (next && next !== name) void run(() => core.renamePath(workspace.id, path, joinPath(parentPath(path), next)), parentPath(path));
            }}
            onCancel={() => setRenaming(null)}
            className="min-w-0 flex-1"
          />
        ) : (
          <span className={`min-w-0 truncate ${bold ? "font-semibold" : ""}`}>{name}</span>
        )}
      </div>
    );
  };

  const rows: React.ReactNode[] = [row(root, workspace.name, true, 0, true)];
  const walk = (dir: string, depth: number) => {
    const state = dirs[dir];
    if (state?.error) rows.push(<div key={`${dir}!`} className="py-1 pr-2 text-xs text-danger" style={{ paddingLeft: depth * 14 + 8 }}>{state.error}</div>);
    for (const e of state?.entries ?? []) {
      const path = joinPath(dir, e.name);
      rows.push(row(path, e.name, e.isDir, depth, false));
      if (e.isDir && expanded.has(path)) walk(path, depth + 1);
    }
  };
  if (expanded.has(root)) walk(root, 1);

  return (
    <div className="flex h-full flex-col bg-surface">
      <div className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">Explorateur</span>
        <IconButton aria-label="Nouveau fichier" size="sm" variant="ghost" onClick={createIn(root, "file")}><FilePlus size={16} strokeWidth={1.75} /></IconButton>
        <IconButton aria-label="Tout replier" size="sm" variant="ghost" onClick={() => setExpanded(new Set([root]))}><ChevronsDownUp size={16} strokeWidth={1.75} /></IconButton>
      </div>
      <div role="tree" aria-label={`Fichiers de ${workspace.name}`} className="min-h-0 flex-1 overflow-auto px-2 pb-2" onContextMenu={(e) => e.target === e.currentTarget && onRowMenu(e, root, true)}>
        {rows}
      </div>
      {menu.element}
    </div>
  );
}
