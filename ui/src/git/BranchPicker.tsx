import { useCallback, useState, type MouseEvent, type ReactNode } from "react";
import { DropdownMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core, type GitBranch } from "../lib/core";
import { useWorkbench } from "../workbench/context";
import { useRunOp } from "./confirmLoss";
import { useGit } from "./gitStore";
import { repoAbsolute, useCompareFiles } from "./compare";
import { ArrowRightLeft, Cloud, GitBranchIcon, GitBranchPlus, GitCompareArrows, GitGraph, GitMerge, Pencil, Trash2 } from "lucide-react";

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
    type: "item", icon: GitCompareArrows, key: "cmp", label: "Comparer avec la copie de travail",
    onSelect: () => void compare(`${name} ↔ copie de travail`, () => core.gitChangedFrom(windowLabel, name), (path) => [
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
    const to = await dialogs.prompt({ title: `Renommer « ${from} »`, label: "Nouveau nom", initialValue: from, confirmLabel: "Renommer" });
    if (to && to !== from) void run({ kind: "renameBranch", from, to });
  };
  const create = async () => {
    const name = await dialogs.prompt({ title: "Nouvelle branche", body: current ? `Depuis ${current}.` : "Depuis HEAD.", label: "Nom", confirmLabel: "Créer et basculer" });
    if (name) void run({ kind: "checkout", target: "HEAD", create: name });
  };
  const deleteRemote = async (b: GitBranch) => {
    const name = b.name.slice(b.remote!.length + 1);
    const ok = await dialogs.confirm({ title: `Supprimer ${b.name} sur ${b.remote} ?`, body: "La branche est supprimée du dépôt distant pour tout le monde.", confirmLabel: "Supprimer" });
    if (ok === true) void run({ kind: "deleteRemoteBranch", remote: b.remote!, name });
  };
  const joins = (name: string): MenuEntry[] => current && name !== current ? [
    { type: "item", icon: GitMerge, key: "merge", label: `Fusionner dans ${current}`, onSelect: () => void run({ kind: "merge", from: name }) },
    { type: "item", icon: GitGraph, key: "rebase", label: `Rebaser ${current} sur ${name}`, onSelect: () => void run({ kind: "rebase", onto: name }) },
  ] : [];

  const items: MenuEntry[] = [
    { type: "item", icon: GitBranchPlus, key: "new", label: "Nouvelle branche…", onSelect: () => void create() },
    { type: "separator", key: "s0" },
    { type: "label", key: "l", label: branches.length ? "Branches locales" : "Chargement des branches…" },
    ...locals.map((b): MenuEntry => ({
      type: "submenu", icon: GitBranchIcon, key: `l:${b.name}`, label: b.head ? `${b.name} (actuelle)` : b.name,
      items: [
        ...(b.head ? [] : [{ type: "item", icon: ArrowRightLeft, key: "co", label: "Basculer", onSelect: () => void run({ kind: "checkout", target: b.name, create: null }) } as MenuEntry]),
        ...joins(b.name),
        ...(b.head ? [] : [compareEntry(b.name)]),
        { type: "separator", key: "s" },
        { type: "item", icon: Pencil, key: "rn", label: "Renommer…", onSelect: () => void rename(b.name) },
        ...(b.head ? [] : [{ type: "item", icon: Trash2, key: "rm", label: "Supprimer", danger: true, onSelect: () => void run({ kind: "deleteBranch", name: b.name, force: true }) } as MenuEntry]),
      ],
    })),
    ...(remotes.length ? [{ type: "label", key: "r", label: "Branches distantes" } as MenuEntry] : []),
    ...remotes.map((b): MenuEntry => {
      const local = b.name.slice(b.remote!.length + 1);
      const exists = locals.some((l) => l.name === local);
      return {
        type: "submenu", icon: Cloud, key: `r:${b.name}`, label: b.name,
        items: [
          { type: "item", icon: ArrowRightLeft, key: "co", label: exists ? `Basculer sur ${local}` : `Basculer (nouvelle branche ${local})`, onSelect: () => void run(exists ? { kind: "checkout", target: local, create: null } : { kind: "checkout", target: b.name, create: local }) },
          ...joins(b.name),
          compareEntry(b.name),
          { type: "separator", key: "s" },
          { type: "item", icon: Trash2, key: "rm", label: `Supprimer sur ${b.remote}…`, danger: true, onSelect: () => void deleteRemote(b) },
        ],
      };
    }),
  ];

  return <><DropdownMenu items={items} align={align} trigger={(open) => trigger((e) => { load(); open(e); })} />{element}</>;
}
