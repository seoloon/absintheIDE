import type { MenuEntry } from "@coresys/cscl-ui";
import { Folder } from "lucide-react";

/** `feat/a`, `feat/b` → a « feat/ » submenu holding `a` and `b`, at every depth, in the order given. */
export function branchTree<T extends { name: string }>(list: T[], key: string, leaf: (b: T, label: string) => MenuEntry, prefix = ""): MenuEntry[] {
  const seen = new Set<string>();
  return list.flatMap((b): MenuEntry[] => {
    const rest = b.name.slice(prefix.length);
    const slash = rest.indexOf("/");
    if (slash < 0) return [leaf(b, rest)];
    const label = rest.slice(0, slash + 1);
    const path = prefix + label;
    if (seen.has(path)) return [];
    seen.add(path);
    return [{ type: "submenu", icon: Folder, key: `${key}/${path}`, label, items: branchTree(list.filter((x) => x.name.startsWith(path)), key, leaf, path) }];
  });
}
