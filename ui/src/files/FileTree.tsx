import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { ChevronRight, ChevronsDownUp, Copy, File, FilePlus, Folder, FolderOpen, FolderPlus, Pencil, SquareTerminal, Trash2 } from "lucide-react";
import { IconButton, InlineRenameInput, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { copyText, useFail } from "../lib/clipboard";
import { core, onCore, revealLabel, type DirEntry } from "../lib/core";
import { baseName, createTarget, joinPath, parentPath, relativePath, withRootSeparator } from "../lib/paths";
import { fileType } from "../lib/fileType";
import { useWorkbench } from "../workbench/context";
import { languageId, pluginMenu } from "../plugins/run";
import { diagnosticsStore, useDiagnosticsVersion } from "../lsp/clients";
import { errorCounts, isUnder } from "../lsp/problems";
import { changeColor, ignoredBy, useGit } from "../git/gitStore";
import { useCompareWith } from "../git/compare";
import { DetectedProject } from "../project/DetectedProject";
import { PanelHeading } from "../dock/PanelHeading";
import { PATH_DRAG } from "../agents/contextChips";
import { tr } from "../lib/i18n.ts";

interface DirState { entries: DirEntry[]; error?: string }
type MenuAnchor = { clientX: number; clientY: number; preventDefault: () => void; stopPropagation?: () => void };

// « Afficher dans l'explorateur de l'IDE » (editor, tab): the file the tree must open down to and select.
let revealRequest: string | null = null;
const revealWatchers = new Set<() => void>();
export function revealInTree(path: string) {
  revealRequest = path;
  for (const w of revealWatchers) w();
}

/** Project explorer (design jet-01: « EXPLORATEUR » header, project root row, rounded selection).
 * Lazy: a folder is read only when it is expanded. */
export function FileTree(props: IDockviewPanelProps) {
  const { workspace, windowLabel, openFile, dock } = useWorkbench();
  const root = workspace.root;
  const [dirs, setDirs] = useState<Record<string, DirState>>({});
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set([root]));
  const [selected, setSelected] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const menu = useContextMenu();
  const compare = useCompareWith();
  const dialogs = useDialogs();
  const tree = useRef<HTMLDivElement>(null);
  const diagnostics = useDiagnosticsVersion(windowLabel);
  const errors = useMemo(() => errorCounts(diagnosticsStore, root), [diagnostics, root]);
  // Each changed file's Git colour (modified, added or untracked, conflicted), by absolute path.
  const git = useGit().info;
  const gitColors = useMemo(() => {
    const colors = new Map<string, string>();
    if (!git?.status || !git.root) return colors;
    for (const e of git.status.entries) {
      const change = e.conflict ? "conflict" : e.worktree !== "none" ? e.worktree : e.index;
      colors.set(joinPath(git.root, withRootSeparator(e.path, git.root)), changeColor(change));
    }
    return colors;
  }, [git]);
  // What Git ignores (`.gitignore`, `.git/info/exclude`, global excludes): quieter, and so is all an ignored folder holds.
  const ignored = useMemo(() => new Set(git?.status?.ignored ?? []), [git]);
  const isIgnored = (path: string) => !!git?.root && ignored.size > 0 && ignoredBy(path, git.root, ignored);

  const load = useCallback(async (dir: string) => {
    try {
      const entries = await core.listDir(workspace.id, dir);
      setDirs((d) => ({ ...d, [dir]: { entries } }));
    } catch (e) {
      setDirs((d) => ({ ...d, [dir]: { entries: [], error: String(e) } }));
    }
  }, [workspace.id]);

  useEffect(() => void load(root), [load, root]);

  // A reveal request: its folders are read and opened, then the row is selected and scrolled to (below).
  const [revealed, setRevealed] = useState<string | null>(null);
  useEffect(() => {
    const take = () => {
      const path = revealRequest;
      if (!path || !isUnder(path, root)) return;
      revealRequest = null;
      const folders: string[] = [];
      for (let d = parentPath(path); d.length > root.length; d = parentPath(d)) folders.push(d);
      void Promise.all(folders.map(load)).then(() => {
        setExpanded((ex) => new Set([...ex, root, ...folders]));
        setSelected(path);
        setRevealed(path);
      });
    };
    revealWatchers.add(take);
    take();
    return () => void revealWatchers.delete(take);
  }, [load, root]);
  useEffect(() => {
    if (!revealed) return;
    const el = tree.current?.querySelector<HTMLElement>(`[data-path="${CSS.escape(revealed)}"]`);
    if (!el) return; // its folder's entries are not rendered yet
    el.scrollIntoView({ block: "nearest" });
    el.focus();
    setRevealed(null);
  });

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

  const fail = useFail();
  const run = async (op: () => Promise<void>, reload: string) => {
    try { await op(); } catch (e) { await fail(e); }
    await load(reload);
  };

  const createIn = (dir: string, kind: "file" | "dir") => async () => {
    const name = await dialogs.prompt({ title: kind === "file" ? tr("fileTree.new_file") : tr("fileTree.new_folder"), label: tr("fileTree.name"), confirmLabel: tr("fileTree.create") });
    if (!name) return;
    const target = joinPath(dir, name);
    await run(() => (kind === "file" ? core.createFile(workspace.id, target) : core.createDir(workspace.id, target)), dir);
    setExpanded((ex) => new Set(ex).add(dir));
    if (kind === "file") openFile(target);
  };

  const trash = async (path: string, isDir: boolean) => {
    const ok = await dialogs.confirm({ title: tr("fileTree.move_to_the_trash", { value: baseName(path) }), body: isDir ? tr("fileTree.the_folder_and_everything_in") : undefined, confirmLabel: tr("fileTree.move_to_trash") });
    if (ok === true) await run(() => core.deletePath(workspace.id, path), parentPath(path));
  };

  const onRowMenu = (e: MenuAnchor, path: string, isDir: boolean) => {
    e.preventDefault();
    e.stopPropagation?.();
    setSelected(path);
    const dir = isDir ? path : parentPath(path);
    const items: MenuEntry[] = [
      { type: "item", icon: FilePlus, key: "nf", label: tr("fileTree.new_file_2"), onSelect: createIn(dir, "file") },
      { type: "item", icon: FolderPlus, key: "nd", label: tr("fileTree.new_folder_2"), onSelect: createIn(dir, "dir") },
    ];
    items.push(
      { type: "separator", key: "s0" },
      { type: "item", icon: Copy, key: "cp", label: tr("fileTree.copy_path"), onSelect: () => void copyText(path, fail) },
    );
    if (!isDir) items.splice(2, 0, { type: "separator", key: "s-cmp" }, compare.menu(path), compare.history(path));
    if (path !== root) items.push({ type: "item", icon: Copy, key: "cr", label: tr("fileTree.copy_relative_path"), onSelect: () => void copyText(relativePath(path, root), fail) });
    items.push(
      { type: "item", icon: FolderOpen, key: "os", label: revealLabel, onSelect: () => void core.revealPath(workspace.id, path).catch(fail) },
      {
        type: "item", icon: SquareTerminal, key: "term", label: tr("fileTree.open_a_terminal_here"),
        onSelect: () => void core.openTerminal(windowLabel, dir).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail),
      },
    );
    if (path !== root) {
      items.push(
        { type: "separator", key: "s" },
        { type: "item", icon: Pencil, key: "rn", label: tr("fileTree.rename"), onSelect: () => setRenaming(path) },
        { type: "item", icon: Trash2, key: "rm", label: tr("fileTree.move_to_trash"), danger: true, onSelect: () => void trash(path, isDir) },
      );
    }
    items.push(...pluginMenu("explorer", isDir ? undefined : languageId(path), { window: windowLabel, file: path }));
    menu.open({ clientX: e.clientX, clientY: e.clientY, preventDefault() {} }, items);
  };

  // Visible rows in display order, for keyboard navigation (roving tabindex: exactly one row is tabbable,
  // the selected one if visible, else the root). Rows render after the walk, once `current` is known.
  const visible: { path: string; isDir: boolean }[] = [];
  let current = root;

  const row = (path: string, name: string, isDir: boolean, depth: number, bold = false) => {
    const open = isDir && expanded.has(path);
    const type = isDir ? null : fileType(name);
    const on = selected === path;
    // Errors of the file, or of everything in the folder (jet-01); not on the project row.
    const n = bold ? 0 : errors.get(path) ?? 0;
    const ignoredRow = !bold && isIgnored(path);
    const el = (
      <div
        key={path}
        role="treeitem"
        data-path={path}
        aria-level={depth + 1}
        aria-expanded={isDir ? open : undefined}
        aria-selected={on}
        tabIndex={path === current ? 0 : -1}
        // A file dragged to the agent's composer becomes a context chip.
        draggable={!isDir}
        onDragStart={(ev) => { ev.dataTransfer.setData(PATH_DRAG, path); ev.dataTransfer.effectAllowed = "copy"; }}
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
              if (next && next !== name) {
                void run(() => core.renamePath(workspace.id, path, joinPath(parentPath(path), next)), parentPath(path));
                refocus(parentPath(path)); // the renamed row comes back with the reload
              } else refocus(path);
            }}
            onCancel={() => { setRenaming(null); refocus(path); }}
            className="min-w-0 flex-1"
          />
        ) : (
          <span
            className={`min-w-0 truncate ${bold ? "font-semibold" : ""} ${n && !isDir ? "text-danger" : ""}`}
            style={n && !isDir ? undefined : ignoredRow ? { color: "var(--absinthe-git-ignored)" } : isDir ? undefined : { color: gitColors.get(path) }}
          >
            {name}
          </span>
        )}
        {n > 0 && <span className={`ml-auto shrink-0 pl-1.5 text-[11px] text-danger ${isDir ? "" : "font-mono"}`}>{n}</span>}
      </div>
    );
    return ignoredRow ? <Tooltip key={path} label={tr("fileTree.ignored_by_git")} side="bottom">{el}</Tooltip> : el;
  };

  const rows: (() => React.ReactNode)[] = [];
  const add = (path: string, name: string, isDir: boolean, depth: number, bold = false) => {
    visible.push({ path, isDir });
    rows.push(() => row(path, name, isDir, depth, bold));
  };
  add(root, workspace.name, true, 0, true);
  const walk = (dir: string, depth: number) => {
    const state = dirs[dir];
    if (state?.error) rows.push(() => <div key={`${dir}!`} className="py-1 pr-2 text-xs text-danger" style={{ paddingLeft: depth * 14 + 8 }}>{state.error}</div>);
    for (const e of state?.entries ?? []) {
      const path = joinPath(dir, e.name);
      add(path, e.name, e.isDir, depth);
      if (e.isDir && expanded.has(path)) walk(path, depth + 1);
    }
  };
  if (expanded.has(root)) walk(root, 1);
  if (selected && visible.some((r) => r.path === selected)) current = selected;

  const target = () => createTarget(visible.find((r) => r.path === selected), root);

  const focusRow = (path: string) => {
    setSelected(path);
    tree.current?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`)?.focus();
  };
  // Keyboard users keep their place once the rename field is gone (after React removed it).
  const refocus = (path: string) => requestAnimationFrame(() => focusRow(path));

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("input")) return; // the rename field has its own keys
    const i = Math.max(0, visible.findIndex((r) => r.path === current));
    const at = visible[i];
    if (!at) return;
    const isOpen = at.isDir && expanded.has(at.path);
    const handled = () => { e.preventDefault(); e.stopPropagation(); };
    switch (e.key) {
      case "ArrowDown": handled(); if (visible[i + 1]) focusRow(visible[i + 1].path); break;
      case "ArrowUp": handled(); if (i > 0) focusRow(visible[i - 1].path); break;
      case "Home": handled(); focusRow(visible[0].path); break;
      case "End": handled(); focusRow(visible[visible.length - 1].path); break;
      case "ArrowRight":
        handled();
        if (at.isDir && !isOpen) toggle(at.path);
        else if (isOpen && visible[i + 1]) focusRow(visible[i + 1].path);
        break;
      case "ArrowLeft":
        handled();
        if (isOpen) toggle(at.path);
        else if (at.path !== root) focusRow(parentPath(at.path));
        break;
      case "Enter": handled(); if (at.isDir) toggle(at.path); else openFile(at.path); break;
      case "F2": if (at.path !== root) { handled(); setRenaming(at.path); } break;
      case "Delete": if (at.path !== root) { handled(); void trash(at.path, at.isDir); } break;
      case "ContextMenu":
      case "F10": {
        if (e.key === "F10" && !e.shiftKey) break;
        handled();
        const r = tree.current?.querySelector<HTMLElement>(`[data-path="${CSS.escape(at.path)}"]`)?.getBoundingClientRect();
        if (r) onRowMenu({ clientX: r.left + 24, clientY: r.bottom, preventDefault() {} }, at.path, at.isDir);
        break;
      }
    }
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <PanelHeading panel={props} className="flex h-9 shrink-0 items-center gap-2 pl-3.5 pr-2.5 text-[11px] font-medium uppercase tracking-[0.06em] text-text-muted">
        <span className="flex-1 truncate">{tr("fileTree.explorer")}</span>
        <Tooltip label={tr("fileTree.new_file")} side="bottom">
          <IconButton aria-label={tr("fileTree.new_file")} size="sm" variant="ghost" onClick={() => void createIn(target(), "file")()}><FilePlus size={16} strokeWidth={1.75} /></IconButton>
        </Tooltip>
        <Tooltip label={tr("fileTree.new_folder")} side="bottom">
          <IconButton aria-label={tr("fileTree.new_folder")} size="sm" variant="ghost" onClick={() => void createIn(target(), "dir")()}><FolderPlus size={16} strokeWidth={1.75} /></IconButton>
        </Tooltip>
        <Tooltip label={tr("fileTree.collapse_all")} side="bottom">
          <IconButton aria-label={tr("fileTree.collapse_all")} size="sm" variant="ghost" onClick={() => setExpanded(new Set([root]))}><ChevronsDownUp size={16} strokeWidth={1.75} /></IconButton>
        </Tooltip>
      </PanelHeading>
      <div
        ref={tree}
        role="tree"
        aria-label={tr("fileTree.files_of", { name: workspace.name })}
        className="min-h-0 flex-1 overflow-auto px-2 pb-2"
        onKeyDown={onKeyDown}
        onContextMenu={(e) => e.target === e.currentTarget && onRowMenu(e, root, true)}
      >
        {rows.map((r) => r())}
      </div>
      <DetectedProject />
      {menu.element}
      {compare.element}
    </div>
  );
}
