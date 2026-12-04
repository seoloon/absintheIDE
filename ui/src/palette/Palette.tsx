import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Braces, CornerDownRight, FolderOpen, Search } from "lucide-react";
import { Kbd, useContextMenu, useDialogs, useOverlayStack, type MenuEntry } from "@coresys/cscl-ui";
import { LSPPlugin } from "@codemirror/lsp-client";
import type { EditorView } from "@codemirror/view";
import { core, type FileHit, type LspRange, type RecentProject, type WorkspaceSymbol } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { joinPath, pathToUri, relativePath, withRootSeparator } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { chooseAndOpenProject } from "../workbench/openProject";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMac } from "../workbench/keymap";
import { editorCommands } from "../editor/commands";
import { languageName } from "../editor/languages";
import { activeEditorPath, useDebugActions } from "../debug/DebugToolbar";
import { chooseConfig } from "../debug/session";
import { offsetOf } from "../lsp/diagnostics";
import { viewFor } from "../lsp/workspace";
import { projectView, useProject } from "../project/projectStore";
import { runItems, type RunItem } from "../project/runConfigs";
import { useRunActions } from "../project/RunWidget";
import { commands as registered, type Ctx } from "../commands/registry";
import { fuzzyFilter } from "../commands/fuzzy";
import { limitOf, parseInput, rankCommands, rankProjects, rankScripts, splitCommand, TABS, type Source, type Tab } from "./sources";

// The palette (conception phase 3 §5, jet-01 `Palette.png`): one field over the project's scripts and tasks, the
// commands of the registry, the files (matched in the core), the symbols (`@`, the language servers) and the recent
// projects; `:` goes to a line. Built on cscl-ui's primitives (its `CommandPalette` has no tabs, footer or highlights).
// Nothing is asked of the core before the first keystroke but what the window already has (open editors).

interface Item {
  key: string;
  icon: ReactNode;
  label: ReactNode;
  detail?: ReactNode;
  run: () => void;
  /** `Tab` and right-click: the item's other actions. */
  actions?: () => MenuEntry[];
}
interface Group { title: string; items: Item[] }

const ICON = 16;
const play = (active: boolean) => (
  <svg width={ICON} height={ICON} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinejoin="round" aria-hidden="true" className={active ? "shrink-0 text-accent" : "shrink-0 text-text-muted"}>
    <path d="M7 4.5v15l12-7.5Z" />
  </svg>
);

/** Keycaps without « + » between them (jet-01). */
function Keys({ label }: { label: string }) {
  const keys = isMac ? Array.from(label) : label.split("+");
  return <span className="flex shrink-0 gap-[3px]">{keys.map((k, i) => <Kbd key={i} keys={[k]} />)}</span>;
}

/** `text` with the letters at `positions` (UTF-16 offsets from `offset`) in the accent colour. */
function Highlighted({ text, positions, offset = 0 }: { text: string; positions: number[]; offset?: number }) {
  const marks = new Set(positions.map((p) => p - offset));
  const parts: ReactNode[] = [];
  let run = "", on = false;
  const flush = (i: number) => { if (run) parts.push(on ? <b key={i} className="font-semibold text-accent">{run}</b> : <Fragment key={i}>{run}</Fragment>); run = ""; };
  for (let i = 0; i < text.length; i++) {
    if (marks.has(i) !== on) { flush(i); on = !on; }
    run += text[i];
  }
  flush(text.length);
  return <>{parts}</>;
}

/** The script's tool for the mockup's « Cargo · crates/core », « pnpm · ui ». */
function toolOf(item: RunItem): string {
  if (item.source === "cargo") return "Cargo";
  if (item.source === "tauri") return "Tauri";
  if (item.source === "uv") return "uv";
  if (item.source === "run") return "run.toml";
  // The folder's own manager, else the root's (a pnpm workspace's package has no lockfile of its own).
  const node = projectView().profile?.packageManagers.filter((m) => m.kind !== "cargo" && m.kind !== "uv" && m.kind !== "pip") ?? [];
  return (node.find((m) => m.dir === item.cwd) ?? node.find((m) => m.dir === ""))?.kind ?? "npm";
}

/** `textDocument/documentSymbol` of an editor, flattened (`DocumentSymbol` trees or `SymbolInformation` lists). */
async function documentSymbols(view: EditorView, path: string): Promise<WorkspaceSymbol[]> {
  const plugin = LSPPlugin.get(view);
  if (!plugin) return [];
  type Doc = { name: string; kind: number; range?: LspRange; selectionRange?: LspRange; location?: { range: LspRange }; containerName?: string; children?: Doc[] };
  const list = await plugin.client.request<object, Doc[] | null>("textDocument/documentSymbol", { textDocument: { uri: plugin.uri } }).catch(() => null);
  const out: WorkspaceSymbol[] = [];
  const walk = (d: Doc, container: string | null) => {
    const range = d.selectionRange ?? d.range ?? d.location?.range;
    if (range) out.push({ name: d.name, kind: d.kind, container: d.containerName ?? container, path, range, server: "" });
    d.children?.forEach((c) => walk(c, d.name));
  };
  (list ?? []).forEach((d) => walk(d, null));
  return out;
}

/** Records how long the palette took to show something (`performance.measure`, read by the measuring scripts). */
const painted = (name: string, start: number) =>
  requestAnimationFrame(() => requestAnimationFrame(() => performance.measure(name, { start, end: performance.now() })));

export function Palette({ tab: initialTab, text: initialText, onClose }: { tab: Tab; text: string; onClose: () => void }) {
  const wb = useWorkbench();
  const { windowLabel, workspace, dock } = wb;
  const project = useProject();
  const label = useShortcutLabel();
  const dialogs = useDialogs();
  const fail = useFail();
  const menu = useContextMenu();
  const tasks = useRunActions();
  const debug = useDebugActions();
  const [text, setText] = useState(initialText);
  const [tab, setTab] = useState(initialTab);
  const [active, setActive] = useState(0);
  const [files, setFiles] = useState<{ query: string; hits: FileHit[] } | null>(null);
  const [symbols, setSymbols] = useState<{ query: string; list: WorkspaceSymbol[]; local: boolean } | null>(null);
  const [recent, setRecent] = useState<RecentProject[] | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const typedAt = useRef<number | null>(null);
  useOverlayStack(onClose);

  // What the commands are asked in: the active editor's file, language and selection, the project's profile.
  const editor = useMemo(() => editorCommands(dock?.activePanel?.id), [dock]);
  const ctx = useMemo<Ctx>(() => {
    const file = activeEditorPath(dock) ?? undefined;
    const sel = editor?.view?.state.selection.main;
    return {
      windowLabel, workspace, file, language: file ? languageName(file) : undefined, profile: projectView().profile ?? undefined,
      selection: sel && !sel.empty ? { from: sel.from, to: sel.to, text: editor!.view!.state.sliceDoc(sel.from, sel.to) } : undefined,
    };
  }, [dock, editor, windowLabel, workspace]);

  const parsed = parseInput(text, tab);
  const { query, sources } = parsed;
  const wants = (s: Source) => sources.includes(s);
  const [wantFiles, wantSymbols, wantProjects] = [wants("files"), wants("symbols"), wants("projects")];

  useLayoutEffect(() => {
    const start = performance.getEntriesByName("palette-open-start", "mark").slice(-1)[0]?.startTime;
    if (start !== undefined) painted("palette-open", start);
    const before = document.activeElement as HTMLElement | null;
    input.current?.focus();
    // Closed without going anywhere (Esc, a click outside): focus goes back where it was (the editor).
    return () => {
      const now = document.activeElement;
      if (!now || now === document.body || now.closest("[role=dialog]")) before?.focus?.({ preventScroll: true });
    };
  }, []);

  // Files: matched in the core at each keystroke (the latest answer shown).
  const fileLimit = limitOf("files", parsed.tab);
  useEffect(() => {
    if (!wantFiles || !query) return;
    let alive = true;
    core.paletteFiles(windowLabel, query, fileLimit).then((hits) => alive && setFiles({ query, hits }), () => alive && setFiles({ query, hits: [] }));
    return () => { alive = false; };
  }, [query, fileLimit, wantFiles, windowLabel]);
  useEffect(() => {
    if (typedAt.current !== null && files?.query === query) {
      painted("palette-filter", typedAt.current);
      typedAt.current = null;
    }
  }, [files, query]);

  // Symbols: the project's (`workspace/symbol`), else the active editor's; asked once typing pauses.
  useEffect(() => {
    if (!wantSymbols) return;
    let alive = true;
    const t = setTimeout(async () => {
      const list = query ? await core.lspWorkspaceSymbols(windowLabel, query).catch(() => []) : [];
      // The servers' lists merged, ranked like the rest of the palette (a server's own order means nothing to another's).
      const ranked = fuzzyFilter(query, list, (s) => s.name).map((h) => h.item);
      if (list.length || !editor?.view || !ctx.file) return alive && setSymbols({ query, list: ranked.length ? ranked : list, local: false });
      const local = await documentSymbols(editor.view, ctx.file);
      if (alive) setSymbols({ query, list: fuzzyFilter(query, local, (s) => s.name).map((h) => h.item), local: true });
    }, 150);
    return () => { alive = false; clearTimeout(t); };
  }, [query, wantSymbols, windowLabel]);

  // Recent projects: once something is typed, or on their tab.
  useEffect(() => {
    if (wantProjects && (query || parsed.tab === "projects") && !recent) void core.recentProjects().then(setRecent, () => setRecent([]));
  }, [query, parsed.tab, recent, wantProjects]);

  const close = (then: () => unknown) => { onClose(); void Promise.resolve().then(then); };
  const rel = (path: string) => relativePath(path, workspace.root).replace(/\\/g, "/");
  const abs = (projectRel: string) => joinPath(workspace.root, withRootSeparator(projectRel, workspace.root));

  /** Opens `path` (absolute), at `range` when given; `beside`: in a new group on the right. */
  const openAt = async (path: string, range?: LspRange, beside = false) => {
    const panel = await core.openFile(windowLabel, path);
    const p = dock?.getPanel(panel.id);
    if (beside && dock && p) p.api.moveTo({ group: dock.addGroup({ referenceGroup: p.group.id, direction: "right" }) });
    p?.api.setActive();
    if (!range) return;
    const view = await viewFor(pathToUri(path), 5000);
    if (!view) return;
    view.focus();
    view.dispatch({ selection: { anchor: offsetOf(view.state.doc, range.start) }, scrollIntoView: true });
  };
  const fileActions = (path: string): MenuEntry[] => [
    { type: "item", key: "open", label: "Ouvrir", shortcut: "Entrée", onSelect: () => close(() => openAt(path).catch(fail)) },
    { type: "item", key: "beside", label: "Ouvrir à côté", onSelect: () => close(() => openAt(path, undefined, true).catch(fail)) },
    { type: "item", key: "reveal", label: "Afficher dans l’explorateur de l’IDE", onSelect: () => close(() => wb.revealFile(path)) },
    ...(ctx.file && ctx.file !== path ? [{
      type: "item", key: "compare", label: "Comparer avec le fichier actif",
      onSelect: () => close(() => core.openDiff(windowLabel, { kind: "worktree", path: ctx.file! }, { kind: "worktree", path }).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail)),
    } as MenuEntry] : []),
    { type: "separator", key: "s" },
    { type: "item", key: "copy", label: "Copier le chemin", onSelect: () => close(() => copyText(path, fail)) },
    { type: "item", key: "rel", label: "Copier le chemin relatif", onSelect: () => close(() => copyText(rel(path), fail)) },
  ];

  const groups: Group[] = [];
  const push = (title: string, items: Item[]) => items.length && groups.push({ title, items });

  if (wants("scripts")) {
    const ranked = rankScripts(query, runItems(project.profile, project.runs)).slice(0, limitOf("scripts", parsed.tab));
    push("Scripts et tâches", ranked.map(({ item }) => {
      const [head, args] = item.source === "run" ? [item.display, item.command] : splitCommand(item.command);
      const debugName = item.debug;
      return {
        key: `script:${item.id}`,
        icon: null,
        label: <>{head}{args && <span className="text-text-muted"> {args}</span>}</>,
        detail: <span className="text-[12px] text-text-muted">{[toolOf(item), item.cwd].filter(Boolean).join(" · ")}</span>,
        run: () => close(() => tasks.run(item)),
        actions: () => [
          { type: "item", key: "run", label: "Exécuter", shortcut: "Entrée", onSelect: () => close(() => tasks.run(item)) },
          { type: "item", key: "debug", label: debugName ? `Déboguer (${debugName})` : "Déboguer (aucune configuration liée)", disabled: !debugName, onSelect: () => close(() => { chooseConfig(debugName!); debug.debugOrContinue(); }) },
          { type: "item", key: "term", label: "Ouvrir un terminal dans son dossier", onSelect: () => close(() => core.openTerminal(windowLabel, item.cwd ? abs(item.cwd) : undefined).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail)) },
          { type: "separator", key: "s" },
          { type: "item", key: "copy", label: "Copier la commande", onSelect: () => close(() => copyText(item.command, fail)) },
        ],
      };
    }));
  }
  if (wants("commands")) {
    const ranked = rankCommands(query, registered(ctx)).slice(0, limitOf("commands", parsed.tab));
    push("Commandes", ranked.map(({ item: c }) => {
      const Icon = c.icon ?? CornerDownRight;
      const keys = c.shortcut && label(c.shortcut);
      const run = () => close(() => c.run(ctx));
      return {
        key: `cmd:${c.id}`, icon: <Icon size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />, label: c.title,
        detail: keys ? <Keys label={keys} /> : <span className="text-[12px] text-text-muted">{c.category}</span>, run,
        actions: () => [{ type: "item", key: "run", label: "Exécuter", shortcut: keys || "Entrée", onSelect: run }],
      };
    }));
  }
  if (wants("files")) {
    // Before typing: the files this window has open (no question to the core).
    const hits: FileHit[] = query
      ? files?.hits ?? []
      : (dock?.panels ?? []).map((p) => (p.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind)
        .filter((k) => k?.type === "editor" && k.path).map((k) => ({ path: rel(k!.path!), score: 0, positions: [] }))
        .filter((h, i, all) => all.findIndex((o) => o.path === h.path) === i).slice(0, limitOf("files", parsed.tab));
    push(query ? "Fichiers" : "Fichiers ouverts", hits.map((h) => {
      const cut = h.path.lastIndexOf("/") + 1;
      const name = h.path.slice(cut);
      const type = fileType(name);
      const path = abs(h.path);
      return {
        key: `file:${h.path}`,
        icon: <span className="w-4 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color ?? "var(--color-text-muted)" }}>{type?.label ?? ""}</span>,
        label: <Highlighted text={name} positions={h.positions} offset={cut} />,
        detail: <span className="truncate font-mono text-[11.5px] text-text-muted">{h.path.slice(0, Math.max(0, cut - 1))}</span>,
        run: () => close(() => openAt(path).catch(fail)),
        actions: () => fileActions(path),
      };
    }));
  }
  if (wants("symbols") && symbols) {
    push(symbols.local ? "Symboles du fichier" : "Symboles", symbols.list.slice(0, limitOf("symbols", parsed.tab)).map((s, i) => {
      const where = `${rel(s.path)}:${s.range.start.line + 1}`;
      return {
        key: `sym:${i}:${s.name}:${where}`,
        icon: <Braces size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
        label: <>{s.name}{s.container && <span className="text-text-muted"> · {s.container}</span>}</>,
        detail: <span className="truncate font-mono text-[11.5px] text-text-muted">{where}</span>,
        run: () => close(() => openAt(s.path, s.range).catch(fail)),
        actions: () => [
          { type: "item", key: "open", label: "Ouvrir", shortcut: "Entrée", onSelect: () => close(() => openAt(s.path, s.range).catch(fail)) },
          { type: "item", key: "beside", label: "Ouvrir à côté", onSelect: () => close(() => openAt(s.path, s.range, true).catch(fail)) },
          { type: "separator", key: "s" },
          { type: "item", key: "name", label: "Copier le nom", onSelect: () => close(() => copyText(s.name, fail)) },
          { type: "item", key: "where", label: "Copier chemin:ligne", onSelect: () => close(() => copyText(where, fail)) },
        ],
      };
    }));
  }
  if (wants("projects") && recent && (query || parsed.tab === "projects")) {
    const others = recent.filter((r) => r.path !== workspace.root);
    push("Projets récents", rankProjects(query, others).slice(0, limitOf("projects", parsed.tab)).map(({ item: r }) => ({
      key: `proj:${r.path}`,
      icon: <FolderOpen size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
      label: r.name,
      detail: <span className="truncate font-mono text-[11.5px] text-text-muted">{r.path}</span>,
      run: () => close(() => chooseAndOpenProject(windowLabel, true, dialogs, r.path)),
      actions: () => [
        { type: "item", key: "open", label: "Ouvrir…", shortcut: "Entrée", onSelect: () => close(() => chooseAndOpenProject(windowLabel, true, dialogs, r.path)) },
        { type: "item", key: "new", label: "Ouvrir dans une nouvelle fenêtre", onSelect: () => close(() => core.openProject(r.path, windowLabel, "newWindow").catch(fail)) },
        { type: "separator", key: "s" },
        { type: "item", key: "copy", label: "Copier le chemin", onSelect: () => close(() => copyText(r.path, fail)) },
      ],
    })));
  }
  if (wants("line")) {
    const view = editor?.view;
    const lines = view?.state.doc.lines ?? 0;
    const line = parsed.line && Math.min(Math.max(parsed.line, 1), lines);
    push("Ligne", [{
      key: "line",
      icon: <CornerDownRight size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
      label: !view ? "Aucun éditeur actif" : line ? `Aller à la ligne ${line}` : `Tapez un numéro de ligne (1 à ${lines})`,
      detail: ctx.file && <span className="truncate font-mono text-[11.5px] text-text-muted">{rel(ctx.file)}</span>,
      run: () => {
        if (!view || !line) return;
        close(() => {
          view.focus();
          view.dispatch({ selection: { anchor: view.state.doc.line(line).from }, scrollIntoView: true });
        });
      },
    }]);
  }

  const flat = groups.flatMap((g) => g.items);
  const current = Math.min(active, Math.max(flat.length - 1, 0));
  const move = (d: number) => {
    if (!flat.length) return;
    const next = (current + d + flat.length) % flat.length;
    setActive(next);
    list.current?.querySelector(`[data-index="${next}"]`)?.scrollIntoView({ block: "nearest" });
  };
  const openActions = (i: number, at?: { clientX: number; clientY: number }) => {
    const item = flat[i];
    if (!item?.actions) return;
    const row = list.current?.querySelector(`[data-index="${i}"]`)?.getBoundingClientRect();
    const point = at ?? { clientX: row ? row.right - 160 : 0, clientY: row ? row.bottom : 0 };
    menu.open({ ...point, preventDefault: () => {} }, item.actions());
  };
  const chooseTab = (t: Tab) => {
    setTab(t);
    setActive(0);
    // A prefix chose another tab: the tab clicked wins.
    if (/^\s*[>@:]/.test(text)) setText(text.trimStart().slice(1));
    input.current?.focus();
  };

  const empty = query ? "Aucun résultat" : wants("symbols") ? "Tapez le nom d’un symbole" : wants("projects") ? "Aucun projet récent" : "Tapez pour chercher";
  let index = -1;
  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/[.62] px-6 pt-[92px]"
      onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}
    >
      <div role="dialog" aria-modal="true" aria-labelledby="palette-input" className="w-full max-w-[680px] overflow-hidden rounded-lg border border-border bg-surface shadow-float">
        <div className="flex items-center gap-2.5 border-b border-border pl-4 pr-3.5">
          <Search size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />
          <label htmlFor="palette-input" className="sr-only">Rechercher ou lancer une commande</label>
          <input
            id="palette-input"
            ref={input}
            value={text}
            placeholder="Rechercher ou lancer une commande"
            autoComplete="off"
            spellCheck={false}
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={flat.length ? `palette-${current}` : undefined}
            onChange={(e) => { typedAt.current = e.nativeEvent.timeStamp; setText(e.target.value); setActive(0); }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") { e.preventDefault(); move(1); }
              else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
              else if (e.key === "Enter") { e.preventDefault(); flat[current]?.run(); }
              else if (e.key === "Tab") { e.preventDefault(); openActions(current); }
            }}
            className="h-[52px] min-w-0 flex-1 bg-transparent text-base text-text outline-none placeholder:text-text-muted"
          />
          <span className="inline-flex h-[22px] shrink-0 items-center rounded-[6px] border border-border bg-surface-raised px-2 text-[11px] text-text-muted">{workspace.name}</span>
          <Kbd keys={["Esc"]} />
        </div>
        <div role="tablist" aria-label="Sources" className="flex gap-1 border-b border-border px-2.5 py-2">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={parsed.tab === t.id}
              tabIndex={-1}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => chooseTab(t.id)}
              className={`inline-flex h-[26px] items-center rounded-md px-2.5 text-[12px] font-medium ${parsed.tab === t.id ? "bg-accent-muted text-accent" : "text-text-muted hover:bg-surface-hover hover:text-text"}`}
            >
              {t.label}
            </button>
          ))}
        </div>
        <div ref={list} id="palette-list" role="listbox" aria-label="Résultats" className="max-h-[calc(100vh-280px)] overflow-y-auto px-1.5 pb-1.5 pt-1 text-[13.5px]">
          {!flat.length && <p className="px-2.5 py-6 text-center text-[12px] text-text-muted">{empty}</p>}
          {groups.map((g) => (
            <div key={g.title} role="group" aria-label={g.title}>
              <p className="px-2.5 pb-1 pt-2.5 text-[12px] text-text-muted">{g.title}</p>
              {g.items.map((item) => {
                const i = ++index;
                const on = i === current;
                return (
                  <div
                    key={item.key}
                    id={`palette-${i}`}
                    data-index={i}
                    role="option"
                    aria-selected={on}
                    onMouseMove={() => i !== current && setActive(i)}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => item.run()}
                    onContextMenu={(e) => { e.preventDefault(); setActive(i); openActions(i, e); }}
                    className={`flex h-[38px] cursor-default items-center gap-2.5 whitespace-nowrap rounded-[6px] pl-2.5 pr-2.5 text-text ${on ? "bg-accent-muted" : "hover:bg-surface-hover"}`}
                  >
                    {item.icon ?? play(on)}
                    <span className="min-w-0 flex-1 truncate">{item.label}</span>
                    {item.detail && <span className="flex min-w-0 max-w-[55%] shrink-0 justify-end">{item.detail}</span>}
                    {on && <Kbd keys={["↵"]} />}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
        <div className="flex items-center gap-3.5 border-t border-border px-4 py-2.5 text-[11.5px] text-text-muted">
          <span className="flex items-center gap-[5px]"><Kbd keys={["↑"]} /><Kbd keys={["↓"]} />naviguer</span>
          <span className="flex items-center gap-[5px]"><Kbd keys={["↵"]} />exécuter</span>
          <span className="flex items-center gap-[5px]"><Kbd keys={["Tab"]} />actions</span>
          <span className="flex-1" />
          <span>
            <span className="font-mono text-text">&gt;</span> commandes · <span className="font-mono text-text">@</span> symboles · <span className="font-mono text-text">:</span> ligne
          </span>
        </div>
      </div>
      {menu.element}
    </div>,
    document.body,
  );
}
