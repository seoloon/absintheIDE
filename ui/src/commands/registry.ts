import type { LucideIcon } from "lucide-react";
import type { Chunk } from "@codemirror/merge";
import type { ProjectProfile, WorkspaceInfo } from "../lib/core.ts";
import type { LspDiagnostic } from "../lsp/diagnostics.ts";
import type { ShortcutId } from "../workbench/keymap.ts";
import type { EditorCommands } from "../editor/commands.ts";

// The command registry (conception phase 3 §5): an action is declared once; the palette, the menus and the quick
// actions read it. Its keys stay in `BINDINGS` (`shortcut` names one), the single source of the combinations.

/** Where a command is asked from: the window, its project, and the active editor's file, selection, diagnostics… */
export interface Ctx {
  windowLabel: string;
  workspace?: WorkspaceInfo;
  file?: string;
  language?: string;
  selection?: { from: number; to: number; text: string };
  diagnostics?: LspDiagnostic[];
  gitHunk?: Chunk;
  profile?: ProjectProfile;
  /** The code editor `Alt+Entrée` was pressed in: its view (text, cursor) and its panel's actions. */
  editor?: EditorCommands;
}

export interface Command {
  id: string;
  title: string;
  /** The title where it is offered, when it says more there (« Mettre à jour vers 1.0.229 »). */
  titleIn?: (ctx: Ctx) => string;
  category: string;
  shortcut?: ShortcutId;
  icon?: LucideIcon;
  /** Offered only where this holds (default: everywhere). */
  when?: (ctx: Ctx) => boolean;
  /** A quick action: listed by `Alt+Entrée` after the language server's corrections (`contextCommands`). */
  quick?: boolean;
  run: (ctx: Ctx) => void | Promise<void>;
}

const registry = new Map<string, Command>();

/** Declares `c` (an id declared again replaces the previous one); returns its removal. */
export function registerCommand(c: Command): () => void {
  registry.set(c.id, c);
  return () => {
    if (registry.get(c.id) === c) registry.delete(c.id);
  };
}

/** The commands available in `ctx`, in the order they were declared. */
export function commands(ctx: Ctx): Command[] {
  return [...registry.values()].filter((c) => !c.when || c.when(ctx));
}

export const getCommand = (id: string): Command | undefined => registry.get(id);
