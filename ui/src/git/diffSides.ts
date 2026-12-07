import { tr } from "../lib/i18n.ts";
/** One side of a diff panel (mirrors the core's `DiffSide`). `rev`: `HEAD`, `INDEX`, `:1` / `:2` / `:3` (a conflict's
 * base, ours, theirs) or a commit, `path` from the repository root (`/`); `worktree`: the core document (`doc`, given
 * by the core), editable; `file`: any file, read-only; `text`: the clipboard, never saved. */
export type DiffSide =
  | { kind: "rev"; rev: string; path: string }
  | { kind: "worktree"; path: string; doc?: number | null }
  | { kind: "file"; path: string }
  | { kind: "text"; label: string; text: string }
  | { kind: "agent"; session: string; path: string; part: "user" | "agent" };

const STAGES: Record<string, string> = { HEAD: "HEAD", INDEX: "index", ":1": "base", ":2": tr("diffSides.ours"), ":3": tr("diffSides.theirs") };

const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** How a side is named in the header: `HEAD`, `index`, `nôtre`, a short hash, a branch, a file name. */
export function sideLabel(s: DiffSide): string {
  switch (s.kind) {
    case "rev": return STAGES[s.rev] ?? s.rev.replace(/^([0-9a-f]{7})[0-9a-f]{33}/, "$1");
    case "worktree": return tr("diffSides.working_tree");
    case "file": return baseName(s.path);
    case "text": return s.label;
    case "agent": return s.part === "agent" ? tr("diffSides.agent_proposal") : tr("diffSides.working_tree");
  }
}

export const diffTitle = (l: DiffSide, r: DiffSide) => `${sideLabel(l)} ↔ ${sideLabel(r)}`;

/** The file the header names: the right side's, else the left's. */
export function diffFileName(l: DiffSide, r: DiffSide): string {
  const side = r.kind !== "text" ? r : l;
  return side.kind === "text" ? side.label : baseName(side.path);
}

export const editable = (s: DiffSide) => s.kind === "worktree";

export type FileAction = "stage" | "unstage";
export type BlockAction = "discard" | "stage" | "unstage";

/** What the header (« Indexer le fichier » / « Retirer de l'index ») and the block bar offer, by what is compared. */
export function diffActions(l: DiffSide, r: DiffSide): { file: FileAction | null; block: BlockAction[] } {
  const rev = (s: DiffSide, name: string) => s.kind === "rev" && s.rev === name;
  if (rev(l, "INDEX") && r.kind === "worktree") return { file: "stage", block: ["discard", "stage"] };
  if (rev(l, "HEAD") && rev(r, "INDEX")) return { file: "unstage", block: ["unstage"] };
  if (l.kind !== "text" && r.kind === "worktree") return { file: null, block: ["discard"] };
  return { file: null, block: [] };
}
