import { createContext, useContext } from "react";
import type { DockviewApi } from "dockview-react";
import type { WorkspaceInfo } from "../lib/core";

export interface WorkbenchValue {
  windowLabel: string;
  workspace: WorkspaceInfo;
  dock: DockviewApi | null;
  /** Opens (or focuses) an editor on that file. */
  openFile: (path: string) => void;
  /** Focuses the window's « Problèmes », « Cargo », « Sortie », « Console de débogage » (at the bottom) or « Débogage »
   * (beside the explorer) panel, opening it if needed. */
  showPanel: (type: "problems" | "cargo" | "output" | "debug" | "debugConsole" | "history") => void;
  /** « Afficher dans l'explorateur de l'IDE »: shows the project tree, opened down to that file and selecting it. */
  revealFile: (path: string) => void;
}

export const WorkbenchContext = createContext<WorkbenchValue | null>(null);

export function useWorkbench(): WorkbenchValue {
  const v = useContext(WorkbenchContext);
  if (!v) throw new Error("useWorkbench outside <Workbench>");
  return v;
}

export const absintheTheme = { name: "absinthe", className: "dockview-theme-absinthe", gap: 4 };
