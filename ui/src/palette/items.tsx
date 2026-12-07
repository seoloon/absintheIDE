import { Fragment, type ReactNode } from "react";
import { AppWindow, Braces, Sparkles, Bug, Columns2, Copy, CornerDownRight, FileText, FolderOpen, GitCompareArrows, ListTree, Play, SquareTerminal } from "lucide-react";
import type { DialogsValue, MenuEntry } from "@coresys/cscl-ui";
import type { DockviewApi } from "dockview-react";
import { LSPPlugin } from "@codemirror/lsp-client";
import type { EditorView } from "@codemirror/view";
import { core, type FileHit, type LspRange, type RecentProject, type WorkspaceSymbol } from "../lib/core";
import { copyText, type Fail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { Keys } from "../lib/Keys";
import type { WorkbenchValue } from "../workbench/context";
import { chooseAndOpenProject } from "../workbench/openProject";
import type { ShortcutId } from "../workbench/keymap";
import type { useDebugActions } from "../debug/DebugToolbar";
import { chooseConfig } from "../debug/session";
import { projectView } from "../project/projectStore";
import type { RunItem } from "../project/runConfigs";
import type { useRunActions } from "../project/RunWidget";
import type { Command, Ctx } from "../commands/registry";
import { splitCommand } from "./sources";
import { agentName, selectSession, type AgentSpec, type SessionInfo } from "../agents/agentsStore";
import { sendToAgent } from "../agents/fixActions";
import { startSession } from "../agents/actions";
import { tr } from "../lib/i18n.ts";

// The palette's rows, one builder per kind of item: what each shows (jet-01 `Palette.png`), what Entrée runs and what
// `Tab` (or a right click) offers.

export interface Item {
  key: string;
  icon: ReactNode;
  label: ReactNode;
  detail?: ReactNode;
  run: () => void;
  /** `Tab` and right-click: the item's other actions. */
  actions?: () => MenuEntry[];
}
export interface Group { title: string; items: Item[] }

/** What the rows act through: the palette's own (`close`, `openAt`, paths) and the window's. */
export interface Env {
  wb: WorkbenchValue;
  dock: DockviewApi | null;
  ctx: Ctx;
  tasks: ReturnType<typeof useRunActions>;
  debug: ReturnType<typeof useDebugActions>;
  dialogs: DialogsValue;
  fail: Fail;
  label: (id: ShortcutId) => string;
  /** Closes the palette, then runs `then`. */
  close: (then: () => unknown) => void;
  /** Opens `path` (absolute), at `range` when given; `beside`: in a new group on the right. */
  openAt: (path: string, range?: LspRange, beside?: boolean) => Promise<void>;
  /** From / to the project root (`/`-separated). */
  rel: (path: string) => string;
  abs: (projectRel: string) => string;
}

const ICON = 16;
const muted = "truncate font-mono text-[11.5px] text-text-muted";

/** `text` with the letters at `positions` (UTF-16 offsets from `offset`) in the accent colour; by code point, so an
 * astral character stays whole. */
export function Highlighted({ text, positions, offset = 0 }: { text: string; positions: number[]; offset?: number }) {
  const marks = new Set(positions.map((p) => p - offset));
  const parts: ReactNode[] = [];
  let run = "", on = false, at = 0;
  const flush = () => { if (run) parts.push(on ? <b key={at} className="font-semibold text-accent">{run}</b> : <Fragment key={at}>{run}</Fragment>); run = ""; };
  for (const c of text) {
    if (marks.has(at) !== on) { flush(); on = !on; }
    run += c;
    at += c.length;
  }
  flush();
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
export async function documentSymbols(view: EditorView, path: string): Promise<WorkspaceSymbol[]> {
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

export function scriptItem(item: RunItem, e: Env): Item {
  const [head, args] = item.source === "run" ? [item.display, item.command] : splitCommand(item.command);
  const debugName = item.debug;
  const run = () => e.close(() => e.tasks.run(item));
  return {
    key: `script:${item.id}`,
    icon: null,
    label: <>{head}{args && <span className="text-text-muted"> {args}</span>}</>,
    detail: <span className="text-[12px] text-text-muted">{[toolOf(item), item.cwd].filter(Boolean).join(" · ")}</span>,
    run,
    actions: () => [
      { type: "item", icon: Play, key: "run", label: tr("items.run"), shortcut: tr("keys.enter"), onSelect: run },
      { type: "item", icon: Bug, key: "debug", label: debugName ? tr("items.debug", { debugName }) : tr("items.debug_no_linked_configuration"), disabled: !debugName, onSelect: () => e.close(() => { chooseConfig(debugName!); e.debug.debugOrContinue(); }) },
      { type: "item", icon: SquareTerminal, key: "term", label: tr("items.open_a_terminal_in_its"), onSelect: () => e.close(() => core.openTerminal(e.wb.windowLabel, item.cwd ? e.abs(item.cwd) : undefined).then((p) => e.dock?.getPanel(p.id)?.api.setActive(), e.fail)) },
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "copy", label: tr("items.copy_command"), onSelect: () => e.close(() => copyText(item.command, e.fail)) },
    ],
  };
}

export function commandItem(c: Command, e: Env): Item {
  const Icon = c.icon ?? CornerDownRight;
  const keys = c.shortcut && e.label(c.shortcut);
  const run = () => e.close(() => c.run(e.ctx));
  return {
    key: `cmd:${c.id}`, icon: <Icon size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />, label: c.title,
    detail: keys ? <Keys label={keys} /> : <span className="text-[12px] text-text-muted">{c.category}</span>, run,
    actions: () => [{ type: "item", icon: Play, key: "run", label: tr("items.run"), shortcut: keys || tr("keys.enter"), onSelect: run }],
  };
}

/** `h.path` from the project root; `stale`: an answer to an earlier query, shown without highlights until the new one. */
export function fileItem(h: FileHit, e: Env, stale = false): Item {
  const cut = h.path.lastIndexOf("/") + 1;
  const name = h.path.slice(cut);
  const type = fileType(name);
  const path = e.abs(h.path);
  const { ctx, close, openAt, fail } = e;
  return {
    key: `file:${h.path}`,
    icon: <span className="w-4 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color ?? "var(--color-text-muted)" }}>{type?.label ?? ""}</span>,
    label: <Highlighted text={name} positions={stale ? [] : h.positions} offset={cut} />,
    detail: <span className={muted}>{h.path.slice(0, Math.max(0, cut - 1))}</span>,
    run: () => close(() => openAt(path).catch(fail)),
    actions: () => [
      { type: "item", icon: FileText, key: "open", label: tr("items.open"), shortcut: tr("keys.enter"), onSelect: () => close(() => openAt(path).catch(fail)) },
      { type: "item", icon: Columns2, key: "beside", label: tr("items.open_to_the_side"), onSelect: () => close(() => openAt(path, undefined, true).catch(fail)) },
      { type: "item", icon: ListTree, key: "reveal", label: tr("items.reveal_in_the_ide_explorer"), onSelect: () => close(() => e.wb.revealFile(path)) },
      ...(ctx.file && ctx.file !== path ? [{
        type: "item", icon: GitCompareArrows, key: "compare", label: tr("items.compare_with_the_active_file"),
        onSelect: () => close(() => core.openDiff(e.wb.windowLabel, { kind: "worktree", path: ctx.file! }, { kind: "worktree", path }).then((p) => e.dock?.getPanel(p.id)?.api.setActive(), fail)),
      } as MenuEntry] : []),
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "copy", label: tr("items.copy_path"), onSelect: () => close(() => copyText(path, fail)) },
      { type: "item", icon: Copy, key: "rel", label: tr("items.copy_relative_path"), onSelect: () => close(() => copyText(h.path, fail)) },
    ],
  };
}

export function symbolItem(s: WorkspaceSymbol, i: number, e: Env): Item {
  const where = `${e.rel(s.path)}:${s.range.start.line + 1}`;
  const { close, openAt, fail } = e;
  return {
    key: `sym:${i}:${s.name}:${where}`,
    icon: <Braces size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
    label: <>{s.name}{s.container && <span className="text-text-muted"> · {s.container}</span>}</>,
    detail: <span className={muted}>{where}</span>,
    run: () => close(() => openAt(s.path, s.range).catch(fail)),
    actions: () => [
      { type: "item", icon: FileText, key: "open", label: tr("items.open"), shortcut: tr("keys.enter"), onSelect: () => close(() => openAt(s.path, s.range).catch(fail)) },
      { type: "item", icon: Columns2, key: "beside", label: tr("items.open_to_the_side"), onSelect: () => close(() => openAt(s.path, s.range, true).catch(fail)) },
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "name", label: tr("items.copy_name"), onSelect: () => close(() => copyText(s.name, fail)) },
      { type: "item", icon: Copy, key: "where", label: tr("items.copy_path_line"), onSelect: () => close(() => copyText(where, fail)) },
    ],
  };
}

export function projectItem(r: RecentProject, e: Env): Item {
  const open = () => e.close(() => chooseAndOpenProject(e.wb.windowLabel, true, e.dialogs, r.path));
  return {
    key: `proj:${r.path}`,
    icon: <FolderOpen size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
    label: r.name,
    detail: <span className={muted}>{r.path}</span>,
    run: open,
    actions: () => [
      { type: "item", icon: FolderOpen, key: "open", label: tr("items.open_2"), shortcut: tr("keys.enter"), onSelect: open },
      { type: "item", icon: AppWindow, key: "new", label: tr("items.open_in_a_new_window"), onSelect: () => e.close(() => core.openProject(r.path, e.wb.windowLabel, "newWindow").catch(e.fail)) },
      { type: "separator", key: "s" },
      { type: "item", icon: Copy, key: "copy", label: tr("items.copy_path"), onSelect: () => e.close(() => copyText(r.path, e.fail)) },
    ],
  };
}

/** `:N` in the active editor (`view`), clamped to its lines; `wanted`: `null` while no number is typed. */
export function lineItem(view: EditorView | undefined, wanted: number | null, e: Env): Item {
  const lines = view?.state.doc.lines ?? 0;
  const line = wanted && Math.min(Math.max(wanted, 1), lines);
  return {
    key: "line",
    icon: <CornerDownRight size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
    label: !view ? tr("items.no_active_editor") : line ? tr("items.go_to_line", { line }) : tr("items.type_a_line_number_1", { lines }),
    detail: e.ctx.file && <span className={muted}>{e.rel(e.ctx.file)}</span>,
    run: () => {
      if (!view || !line) return;
      e.close(() => {
        view.focus();
        view.dispatch({ selection: { anchor: view.state.doc.line(line).from }, scrollIntoView: true });
      });
    },
  };
}

const STATE: Record<string, string> = { starting: tr("items.starting"), ready: tr("items.ready"), running: tr("status.running"), permission: tr("items.waiting_for_permission"), finished: tr("items.finished"), interrupted: tr("status.interrupted"), error: tr("status.error") };

/** `#`: a session (shown in the conversation panel). */
export function sessionItem(s: SessionInfo, e: Env): Item {
  const open = () => e.close(() => { selectSession(s.id); e.wb.showPanel("agentConversation"); });
  return {
    key: `session:${s.id}`,
    icon: <Sparkles size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
    label: s.title,
    detail: <span className="text-[12px] text-text-muted">{agentName(s.agent)} · {STATE[s.state.state] ?? s.state.state}</span>,
    run: open,
  };
}

/** `#`: « Nouvelle session <agent> ». */
export function newSessionItem(a: AgentSpec, e: Env): Item {
  return {
    key: `new-session:${a.id}`,
    icon: <Sparkles size={ICON} strokeWidth={1.75} className="shrink-0 text-text-muted" />,
    label: tr("items.new_session", { name: a.name }),
    run: () => e.close(() => void startSession(e.dialogs, e.wb.workspace.id, a.id).then((id) => id && e.wb.showPanel("agentConversation"))),
  };
}

/** `#` followed by text: « Demander à l'agent : <text> », to the ready session or a new one. */
export function askItem(text: string, e: Env): Item {
  return {
    key: "ask-agent",
    icon: <Sparkles size={ICON} strokeWidth={1.75} className="shrink-0 text-accent" />,
    label: <>{tr("items.ask_the_agent")}{" "}<span className="text-text-muted">{text}</span></>,
    run: () => e.close(() => void sendToAgent(e.dialogs, e.wb.workspace, [{ type: "text", text }], () => e.wb.showPanel("agentConversation"), text.slice(0, 40)).catch(e.fail)),
  };
}
