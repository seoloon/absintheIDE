import { useCallback, useState } from "react";
import { CommandPalette, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { joinPath, withRootSeparator } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import type { PanelInfo } from "../dock/types";
import type { DiffSide } from "./diffSides";
import { setHistoryPath, useGit } from "./gitStore";
import { Clipboard, FileText, GitBranch, GitCommitHorizontal, GitCompareArrows, History } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** `abs` from the repository root (`/`-separated), or `null` outside it (Windows paths compared without case). */
export function repoPath(abs: string, root: string | null | undefined): string | null {
  if (!root) return null;
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/$/, "");
  const [a, r] = [norm(abs), norm(root)];
  const win = /^[a-z]:/i.test(r);
  const same = win ? a.toLowerCase().startsWith(r.toLowerCase() + "/") : a.startsWith(r + "/");
  return same ? a.slice(r.length + 1) : null;
}

/** A repository path (`/`) as an absolute path with the root's separator. */
export const repoAbsolute = (path: string, root: string) => joinPath(root, withRootSeparator(path, root));

const key = (s: DiffSide) => JSON.stringify({ ...s, doc: undefined });

/** Opens a diff panel in this window, or focuses the one already comparing the same sides. */
export function useOpenDiff(): (left: DiffSide, right: DiffSide) => void {
  const { windowLabel, dock } = useWorkbench();
  const fail = useFail();
  return useCallback((left: DiffSide, right: DiffSide) => {
    const same = dock?.panels.find((p) => {
      const k = (p.params as { info?: PanelInfo } | undefined)?.info?.kind;
      return k?.type === "diff" && key(k.left) === key(left) && key(k.right) === key(right);
    });
    if (same) return same.api.setActive();
    core.openDiff(windowLabel, left, right).then((p) => dock?.getPanel(p.id)?.api.setActive(), fail);
  }, [dock, fail, windowLabel]);
}

export interface PickItem { key: string; label: string; hint?: string }

/** A list to choose from (the palette's look): files of a branch or a stash, branches. `free`: an entry made of what
 * is typed (a commit hash). Resolves to the chosen key, `null` when dismissed. */
export function usePicker() {
  const [req, setReq] = useState<{ title: string; placeholder: string; items: PickItem[]; free?: (q: string) => PickItem | null; resolve: (k: string | null) => void } | null>(null);
  const pick = useCallback((title: string, placeholder: string, items: PickItem[], free?: (q: string) => PickItem | null) =>
    new Promise<string | null>((resolve) => setReq({ title, placeholder, items, free, resolve })), []);
  const element = req && (
    <CommandPalette
      labels={{ placeholder: req.placeholder, search: req.title, results: req.title, noResults: tr("compare.no_result"), escape: tr("compare.esc") }}
      // The palette closes before running the chosen item: « dismissed » is decided after it.
      onClose={() => { setReq(null); void Promise.resolve().then(() => req.resolve(null)); }}
      groups={(q) => {
        const query = q.trim().toLowerCase();
        const item = (i: PickItem) => ({ key: i.key, label: i.label, hint: i.hint, run: () => req.resolve(i.key) });
        const typed = query && req.free?.(q.trim());
        return [
          ...(typed ? [{ title: tr("compare.typed_revision"), items: [item(typed)] }] : []),
          { title: req.title, items: req.items.filter((i) => i.label.toLowerCase().includes(query)).slice(0, 300).map(item) },
        ];
      }}
    />
  );
  return { pick, element };
}

/** A branch or a stash compared: its changed files listed (`load`), the one chosen opened in a diff (`sides`). */
export function useCompareFiles() {
  const openDiff = useOpenDiff();
  const fail = useFail();
  const dialogs = useDialogs();
  const { pick, element } = usePicker();
  const compare = async (title: string, load: () => Promise<string[]>, sides: (path: string) => [DiffSide, DiffSide]) => {
    const files = await load().catch((e) => { void fail(e); return null; });
    if (!files) return;
    if (!files.length) return void dialogs.confirm({ title, body: tr("compare.no_file_differs"), confirmLabel: tr("compare.close"), destructive: false });
    const path = files.length === 1 ? files[0] : await pick(title, tr("compare.file_to_compare"), files.map((f) => ({ key: f, label: f })));
    if (path) openDiff(...sides(path));
  };
  return { compare, element };
}

/** « Comparer avec… » (explorer, tabs, editor): another file, the clipboard, HEAD, a branch or a commit, against the
 * working copy of `abs` (editable). Render `element` (the branch / commit list). */
export function useCompareWith() {
  const { windowLabel, showPanel } = useWorkbench();
  const { info } = useGit();
  const root = info?.root ?? null;
  const openDiff = useOpenDiff();
  const fail = useFail();
  const { pick, element } = usePicker();

  const withRev = (abs: string, rev: string) => {
    const path = repoPath(abs, root);
    if (path) openDiff({ kind: "rev", rev, path }, { kind: "worktree", path: abs });
  };
  const withFile = async (abs: string) => {
    const other = await core.pickCompareFile(windowLabel).catch((e) => { void fail(e); return null; });
    if (other) openDiff({ kind: "file", path: other }, { kind: "worktree", path: abs });
  };
  const withClipboard = (abs: string) => navigator.clipboard.readText().then(
    (text) => openDiff({ kind: "text", label: tr("compare.clipboard"), text }, { kind: "worktree", path: abs }),
    fail,
  );
  const withBranchOrCommit = async (abs: string) => {
    const branches = await core.gitBranches(windowLabel).catch(() => []);
    const items = branches.map((b) => ({ key: b.name, label: b.name, hint: b.head ? tr("compare.current") : b.remote ? tr("compare.remote") : undefined }));
    const rev = await pick(tr("compare.branches"), tr("compare.branch_or_a_commit_hash"), items, (q) => (/^[0-9a-f]{4,40}$/i.test(q) ? { key: q, label: `Commit ${q}` } : null));
    if (rev) withRev(abs, rev);
  };

  /** The « Comparer avec… » submenu for the file `abs`. */
  const menu = (abs: string): MenuEntry => {
    const inRepo = repoPath(abs, root) !== null && !!info?.status;
    return {
      type: "submenu", icon: GitCompareArrows, key: "compare", label: tr("compare.compare_with"),
      items: [
        { type: "item", icon: GitCommitHorizontal, key: "head", label: "HEAD", disabled: !inRepo, onSelect: () => withRev(abs, "HEAD") },
        { type: "item", icon: GitBranch, key: "rev", label: tr("compare.a_branch_or_a_commit"), disabled: !inRepo, onSelect: () => void withBranchOrCommit(abs) },
        { type: "separator", key: "s" },
        { type: "item", icon: FileText, key: "file", label: tr("compare.a_file"), onSelect: () => void withFile(abs) },
        { type: "item", icon: Clipboard, key: "clip", label: tr("compare.the_clipboard"), onSelect: () => void withClipboard(abs) },
      ],
    };
  };
  /** « Historique du fichier »: « Historique » on that file's commits (`--follow`). */
  const history = (abs: string): MenuEntry => {
    const path = repoPath(abs, root);
    return {
      type: "item", icon: History, key: "history", label: tr("compare.file_history"), disabled: !path || !info?.status,
      onSelect: () => { if (path) { setHistoryPath(path); showPanel("history"); } },
    };
  };
  return { menu, history, compareHead: (abs: string) => withRev(abs, "HEAD"), inRepo: (abs: string) => repoPath(abs, root) !== null && !!info?.status, element };
}
