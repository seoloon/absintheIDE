import { useCallback, useState, type MouseEvent, type ReactNode } from "react";
import { DropdownMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitBranch } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { branchTree } from "./branchTree.ts";
import { useGit } from "./gitStore";
import { repoAbsolute, useCompareFiles } from "./compare";
import { ArrowRightLeft, Cloud, GitBranchIcon, GitBranchPlus, GitCompareArrows, GitGraph, GitMerge, Pencil, Trash2 } from "lucide-react";
import { tr } from "../lib/i18n.ts";

/** The branch menu (panel, status bar, title bar): local and remote branches, each with Basculer, Fusionner dans la
 * courante, Rebaser la courante sur, Renommer, Supprimer; « Nouvelle branche… ». Branches are read again each time
 * it opens and when the status changes. */
export function BranchPicker({ trigger, align }: { trigger: (open: (e: MouseEvent<HTMLElement>) => void) => ReactNode; align?: "start" | "end" }) {
  const { windowLabel } = useWorkbench();
  const { info } = useGit();
  const status = info?.status ?? null;
  const dialogs = useDialogs();
  const run = useRunOp();
  const [branches, setBranches] = useState<GitBranch[]>([]);
  const { compare, element } = useCompareFiles();
  const root = useGit().info?.root ?? "";
  const compareEntry = (name: string): MenuEntry => ({
    type: "item", icon: GitCompareArrows, key: "cmp", label: tr("branchPicker.compare_with_the_working_tree"),
    onSelect: () => void compare(tr("branchPicker.working_tree", { name }), () => core.gitChangedFrom(windowLabel, name), (path) => [
      { kind: "rev", rev: name, path },
      { kind: "worktree", path: repoAbsolute(path, root) },
    ]),
  });
  const load = useCallback(() => void core.gitBranches(windowLabel).then(setBranches, () => setBranches([])), [windowLabel]);
  // Read when the menu opens (three pickers per window: never on each status).
  const current = status?.branch ?? null;
  const locals = branches.filter((b) => !b.remote);
  const remotes = branches.filter((b) => b.remote);

  const rename = async (from: string) => {
    const to = await dialogs.prompt({ title: tr("branchPicker.rename", { from }), label: tr("branchPicker.new_name"), initialValue: from, confirmLabel: tr("branchPicker.rename_2") });
    if (to && to !== from) void run({ kind: "renameBranch", from, to });
  };
  const create = async () => {
    const name = await dialogs.prompt({ title: tr("branchPicker.new_branch"), body: current ? tr("branchPicker.from", { current }) : tr("branchPicker.from_head"), label: tr("branchPicker.name"), confirmLabel: tr("branchPicker.create_and_switch") });
    if (name) void run({ kind: "checkout", target: "HEAD", create: name });
  };
  const deleteRemote = async (b: GitBranch) => {
    const name = b.name.slice(b.remote!.length + 1);
    const ok = await dialogs.confirm({ title: tr("branchPicker.delete_on", { name: b.name, remote: b.remote }), body: tr("branchPicker.the_branch_is_deleted_from"), confirmLabel: tr("branchPicker.delete") });
    if (ok === true) void run({ kind: "deleteRemoteBranch", remote: b.remote!, name });
  };
  const joins = (name: string): MenuEntry[] => current && name !== current ? [
    { type: "item", icon: GitMerge, key: "merge", label: tr("branchPicker.merge_into", { current }), onSelect: () => void run({ kind: "merge", from: name }) },
    { type: "item", icon: GitGraph, key: "rebase", label: tr("branchPicker.rebase_onto", { current, name }), onSelect: () => void run({ kind: "rebase", onto: name }) },
  ] : [];

  const items: MenuEntry[] = [
    { type: "item", icon: GitBranchPlus, key: "new", label: tr("branchPicker.new_branch_2"), onSelect: () => void create() },
    { type: "separator", key: "s0" },
    { type: "label", key: "l", label: branches.length ? tr("branchPicker.local_branches") : tr("branchPicker.loading_branches") },
    ...branchTree(locals, "l", (b, name): MenuEntry => ({
      type: "submenu", icon: GitBranchIcon, key: `l:${b.name}`, label: b.head ? tr("branchPicker.current_name", { name }) : name,
      items: [
        ...(b.head ? [] : [{ type: "item", icon: ArrowRightLeft, key: "co", label: tr("branchPicker.switch"), onSelect: () => void run({ kind: "checkout", target: b.name, create: null }) } as MenuEntry]),
        ...joins(b.name),
        ...(b.head ? [] : [compareEntry(b.name)]),
        { type: "separator", key: "s" },
        { type: "item", icon: Pencil, key: "rn", label: tr("branchPicker.rename_3"), onSelect: () => void rename(b.name) },
        ...(b.head ? [] : [{ type: "item", icon: Trash2, key: "rm", label: tr("branchPicker.delete"), danger: true, onSelect: () => void run({ kind: "deleteBranch", name: b.name, force: true }) } as MenuEntry]),
      ],
    })),
    ...(remotes.length ? [{ type: "label", key: "r", label: tr("branchPicker.remote_branches") } as MenuEntry] : []),
    ...branchTree(remotes, "r", (b, name): MenuEntry => {
      const local = b.name.slice(b.remote!.length + 1);
      const exists = locals.some((l) => l.name === local);
      return {
        type: "submenu", icon: Cloud, key: `r:${b.name}`, label: name,
        items: [
          { type: "item", icon: ArrowRightLeft, key: "co", label: exists ? tr("branchPicker.switch_to", { local }) : tr("branchPicker.switch_new_branch", { local }), onSelect: () => void run(exists ? { kind: "checkout", target: local, create: null } : { kind: "checkout", target: b.name, create: local }) },
          ...joins(b.name),
          compareEntry(b.name),
          { type: "separator", key: "s" },
          { type: "item", icon: Trash2, key: "rm", label: tr("branchPicker.delete_on_2", { remote: b.remote }), danger: true, onSelect: () => void deleteRemote(b) },
        ],
      };
    }),
  ];

  return <><DropdownMenu items={items} align={align} trigger={(open) => trigger((e) => { load(); open(e); })} />{element}</>;
}
