import type { DiffSide } from "../git/diffSides";

export type PanelKind =
  | { type: "editor"; doc: number; path: string }
  | { type: "terminal"; termId: number }
  | { type: "files" }
  | { type: "welcome" }
  | { type: "settings" }
  | { type: "markdownPreview"; doc: number; path: string }
  | { type: "problems" }
  | { type: "output" }
  | { type: "plugin"; plugin: string; panel: string; title: string }
  | { type: "cargo" }
  | { type: "routes" }
  | { type: "debug" }
  | { type: "debugConsole" }
  | { type: "git" }
  | { type: "history" }
  | { type: "search" }
  | { type: "dependencies" }
  | { type: "docker" }
  | { type: "dbExplorer" }
  | { type: "sqlConsole"; console: string }
  | { type: "agentConversation" }
  | { type: "agentSessions" }
  | { type: "agentSettings" }
  | { type: "diff"; left: DiffSide; right: DiffSide };
export interface PanelInfo { id: string; title: string; kind: PanelKind }
export type DropPosition = "left" | "right" | "top" | "bottom" | "center";
export interface DropTarget { groupId: string | null; position: DropPosition }
