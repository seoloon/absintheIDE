import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Search } from "lucide-react";
import { Kbd, useContextMenu, useDialogs, useOverlayStack } from "@coresys/cscl-ui";
import { core, type FileHit, type LspRange, type RecentProject, type WorkspaceSymbol } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { joinPath, pathToUri, relativePath, withRootSeparator } from "../lib/paths";
import { Tooltip } from "../lib/Tooltip";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import type { ShortcutId } from "../workbench/keymap";
import { editorCommands } from "../editor/commands";
import { languageName } from "../editor/languages";
import { activeEditorPath, useDebugActions } from "../debug/DebugToolbar";
import { offsetOf } from "../lsp/diagnostics";
import { viewFor } from "../lsp/workspace";
import { projectView, useProject } from "../project/projectStore";
import { runItems } from "../project/runConfigs";
import { useRunActions } from "../project/RunWidget";
import { commands as registered, type Ctx } from "../commands/registry";
import { fuzzyFilter } from "../commands/fuzzy";
import { agentSpecs, openSessions, useAgents } from "../agents/agentsStore";
import { askItem, commandItem, documentSymbols, fileItem, lineItem, newSessionItem, projectItem, scriptItem, sessionItem, symbolItem, type Env, type Group, type Item } from "./items";
import { limitOf, parseInput, rankCommands, rankProjects, rankScripts, TABS, type Tab } from "./sources";
import { tr } from "../lib/i18n.ts";

// The palette (conception phase 3 §5, jet-01 `Palette.png`): one field over the project's scripts and tasks, the
// commands of the registry, the files (matched in the core), the symbols (`@`, the language servers) and the recent
// projects; `:` goes to a line. Built on cscl-ui's primitives (its `CommandPalette` has no tabs, footer or highlights).
// Nothing is asked of the core before the first keystroke but what the window already has (open editors); once the
// palette has shown, the project's file list is walked in the background (`palette_files` with nothing to match).

const ICON = 16;
const play = (active: boolean) => (
  <svg width={ICON} height={ICON} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinejoin="round" aria-hidden="true" className={active ? "shrink-0 text-accent" : "shrink-0 text-text-muted"}>
    <path d="M7 4.5v15l12-7.5Z" />
  </svg>
);

/** The tabs a shortcut opens: their tooltip says which. */
const TAB_KEYS: Partial<Record<Tab, ShortcutId>> = { all: "palette", files: "quickOpen", commands: "commands" };

/** Records how long the palette took to show something (`performance.measure`, read by the measuring scripts). */
const painted = (name: string, start: number, then?: () => void) =>
  requestAnimationFrame(() => requestAnimationFrame(() => { performance.measure(name, { start, end: performance.now() }); then?.(); }));

export function Palette({ tab: initialTab, text: initialText, onClose }: { tab: Tab; text: string; onClose: () => void }) {
  const wb = useWorkbench();
  const agents = useAgents();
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
  const [wantFiles, wantSymbols, wantProjects] = (["files", "symbols", "projects"] as const).map((s) => sources.includes(s));

  useLayoutEffect(() => {
    const start = performance.getEntriesByName("palette-open-start", "mark").slice(-1)[0]?.startTime;
    // Shown: the file list is walked meanwhile (a large project's first query would wait for it otherwise).
    const warm = () => void core.paletteFiles(windowLabel, "", 0).catch(() => {});
    if (start !== undefined) painted("palette-open", start, warm);
    else requestAnimationFrame(warm);
    const before = document.activeElement as HTMLElement | null;
    input.current?.focus();
    // Closed without going anywhere (Esc, a click outside): focus goes back where it was (the editor).
    return () => {
      const now = document.activeElement;
      if (!now || now === document.body || now.closest("[role=dialog]")) before?.focus?.({ preventScroll: true });
    };
  }, [windowLabel]);

  // Files: matched in the core at each keystroke; an answer to an older query is dropped (the core skips the queries
  // overtaken before they ran).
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

  // Symbols: the project's (`workspace/symbol`), else the active editor's; asked once typing pauses, an older answer
  // dropped.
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

  // The rows: computed again when what they show changes, not when the pointer moves over them.
  const groups = useMemo(() => {
    const rel = (path: string) => relativePath(path, workspace.root).replace(/\\/g, "/");
    const env: Env = {
      wb, dock, ctx, tasks, debug, dialogs, fail, label, rel,
      abs: (projectRel) => joinPath(workspace.root, withRootSeparator(projectRel, workspace.root)),
      close: (then) => { onClose(); void Promise.resolve().then(then); },
      openAt: async (path: string, range?: LspRange, beside = false) => {
        const panel = await core.openFile(windowLabel, path);
        const p = dock?.getPanel(panel.id);
        if (beside && dock && p) p.api.moveTo({ group: dock.addGroup({ referenceGroup: p.group.id, direction: "right" }) });
        p?.api.setActive();
        if (!range) return;
        const view = await viewFor(pathToUri(path), 5000);
        if (!view) return;
        view.focus();
        view.dispatch({ selection: { anchor: offsetOf(view.state.doc, range.start) }, scrollIntoView: true });
      },
    };
    const out: Group[] = [];
    const push = (title: string, items: Item[]) => items.length && out.push({ title, items });
    const limit = (s: Parameters<typeof limitOf>[0]) => limitOf(s, parsed.tab);
    if (sources.includes("scripts")) push(tr("palette.scripts_and_tasks"), rankScripts(query, runItems(project.profile, project.runs)).slice(0, limit("scripts")).map((h) => scriptItem(h.item, env)));
    if (sources.includes("commands")) push(tr("palette.commands"), rankCommands(query, registered(ctx)).slice(0, limit("commands")).map((h) => commandItem(h.item, env)));
    if (sources.includes("files")) {
      if (query) push(tr("palette.files"), (files?.hits ?? []).map((h) => fileItem(h, env, files?.query !== query)));
      else {
        // Before typing: the files this window has open (no question to the core).
        const open = (dock?.panels ?? []).map((p) => (p.params as { info?: { kind: { type: string; path?: string } } } | undefined)?.info?.kind)
          .flatMap((k) => (k?.type === "editor" && k.path ? [rel(k.path)] : []));
        push(tr("palette.open_files"), [...new Set(open)].slice(0, limit("files")).map((path) => fileItem({ path, score: 0, positions: [] }, env)));
      }
    }
    if (sources.includes("symbols") && symbols) push(symbols.local ? tr("palette.file_symbols") : tr("palette.symbols"), symbols.list.slice(0, limit("symbols")).map((s, i) => symbolItem(s, i, env)));
    if (sources.includes("projects") && recent && (query || parsed.tab === "projects")) {
      push(tr("palette.recent_projects"), rankProjects(query, recent.filter((r) => r.path !== workspace.root)).slice(0, limit("projects")).map((h) => projectItem(h.item, env)));
    }
    if (sources.includes("agents")) {
      const mine = openSessions(agents).filter((s) => s.project === workspace.root);
      push("Sessions", fuzzyFilter(query, mine, (s) => s.title).map((h) => sessionItem(h.item, env)));
      push("Agents", fuzzyFilter(query, agentSpecs(), (a) => tr("palette.new_session", { name: a.name })).map((h) => newSessionItem(h.item, env)));
      if (query) push(tr("palette.ask"), [askItem(query, env)]);
    }
    if (sources.includes("line")) push(tr("palette.line"), [lineItem(editor?.view, parsed.line, env)]);
    return out;
    // `label`, the hooks' actions and `onClose` are new functions at each render but act the same.
  }, [text, tab, files, symbols, recent, project, ctx, editor, dock, workspace, agents]);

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

  const empty = query ? tr("palette.no_result") : wantSymbols ? tr("palette.type_a_symbol_name") : wantProjects ? tr("palette.no_recent_project") : tr("palette.type_to_search");
  let index = -1;
  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/[.62] px-6 pt-[92px]"
      onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}
    >
      <div role="dialog" aria-modal="true" aria-labelledby="palette-input" className="w-full max-w-[680px] overflow-hidden rounded-lg border border-border bg-surface shadow-float">
        <div className="flex items-center gap-2.5 border-b border-border pl-4 pr-3.5">
          <Search size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />
          <label htmlFor="palette-input" className="sr-only">{tr("palette.search_or_run_a_command")}</label>
          <input
            id="palette-input"
            ref={input}
            value={text}
            placeholder={tr("palette.search_or_run_a_command")}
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
        <div role="tablist" aria-label={tr("palette.sources")} className="flex gap-1 border-b border-border px-2.5 py-2">
          {TABS.map((t) => {
            const button = (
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
            );
            const keys = TAB_KEYS[t.id];
            return keys ? <Tooltip key={t.id} label={t.label} shortcut={label(keys)} side="bottom">{button}</Tooltip> : button;
          })}
        </div>
        <div ref={list} id="palette-list" role="listbox" aria-label={tr("palette.results")} className="scroll-in-padding max-h-[calc(100vh-280px)] overflow-y-auto pb-1.5 pl-1.5 pt-1 text-[13.5px]">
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
          <span className="flex items-center gap-[5px]"><Kbd keys={["↑"]} /><Kbd keys={["↓"]} />{tr("palette.navigate")}</span>
          <span className="flex items-center gap-[5px]"><Kbd keys={["↵"]} />{tr("palette.run")}</span>
          <span className="flex items-center gap-[5px]"><Kbd keys={["Tab"]} />actions</span>
          <span className="flex-1" />
          <span>
            <span className="font-mono text-text">&gt;</span>{" "}{tr("palette.commands_2")}{" "}<span className="font-mono text-text">@</span>{" "}{tr("palette.symbols_2")}{" "}<span className="font-mono text-text">#</span> agents · <span className="font-mono text-text">:</span>{" "}{tr("palette.line_2")}
          </span>
        </div>
      </div>
      {menu.element}
    </div>,
    document.body,
  );
}
