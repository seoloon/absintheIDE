import { createContext, useContext } from "react";
import type { DockviewApi } from "dockview-react";
import type { WorkspaceInfo } from "../lib/core";
import type { ShortcutId } from "./keymap";
import type { Tab } from "../palette/sources";

export interface WorkbenchValue {
  windowLabel: string;
  workspace: WorkspaceInfo;
  dock: DockviewApi | null;
  /** Opens (or focuses) an editor on that file. */
  openFile: (path: string) => void;
  /** Focuses the window's « Problèmes », « Cargo », « Sortie », « Console de débogage » (at the bottom), « Débogage »,
   * the explorer or « Routes » (beside the editors) panel, opening it if needed. */
  showPanel: (type: "problems" | "cargo" | "output" | "debug" | "debugConsole" | "history" | "files" | "routes" | "dependencies" | "docker" | "dbExplorer" | "agentConversation" | "settings") => void;
  /** « Afficher dans l'explorateur de l'IDE »: shows the project tree, opened down to that file and selecting it. */
  revealFile: (path: string) => void;
  /** Does what a window shortcut does (the command registry runs the window's actions through it). */
  runShortcut: (id: ShortcutId) => void;
  /** Opens the palette on `tab`, with `text` typed (`:` for a line). */
  openPalette: (tab?: Tab, text?: string) => void;
}

export const WorkbenchContext = createContext<WorkbenchValue | null>(null);

export function useWorkbench(): WorkbenchValue {
  const v = useContext(WorkbenchContext);
  if (!v) throw new Error("useWorkbench outside <Workbench>");
  return v;
}

export const absintheTheme = { name: "absinthe", className: "dockview-theme-absinthe", gap: 4 };
