import { fuzzyFilter, type FuzzyMatch } from "../commands/fuzzy.ts";

// What the palette lists for what is typed (pure: tested). Prefixes: `>` commands, `@` symbols, `:` line.

export type Tab = "all" | "files" | "commands" | "scripts" | "symbols" | "projects";
export type Source = "scripts" | "commands" | "files" | "symbols" | "projects" | "line";

export const TABS: { id: Tab; label: string }[] = [
  { id: "all", label: "Tout" }, { id: "files", label: "Fichiers" }, { id: "commands", label: "Commandes" },
  { id: "scripts", label: "Scripts" }, { id: "symbols", label: "Symboles" }, { id: "projects", label: "Projets" },
];

export interface Parsed {
  /** The tab shown as chosen: a prefix's. */
  tab: Tab;
  query: string;
  sources: Source[];
  /** `:120`: the line to go to (`null` while it is not a number). */
  line: number | null;
}

const ALL: Source[] = ["scripts", "commands", "files", "projects"];
const PREFIXES: Record<string, Tab> = { ">": "commands", "@": "symbols" };

export function parseInput(input: string, tab: Tab): Parsed {
  const text = input.trimStart();
  if (text.startsWith(":")) {
    const digits = text.slice(1).trim();
    return { tab, query: "", sources: ["line"], line: /^\d+$/.test(digits) ? Number(digits) : null };
  }
  const prefixed = PREFIXES[text[0]];
  const chosen = prefixed ?? tab;
  return { tab: chosen, query: (prefixed ? text.slice(1) : text).trim(), sources: chosen === "all" ? ALL : [chosen as Source], line: null };
}

/** How many of a source « Tout » shows (a few of each), and a tab of its own (the core sends at most 50 files). */
export const limitOf = (source: Source, tab: Tab): number => (tab !== "all" ? 50 : source === "files" ? 5 : 3);

/** A task of the run island (`RunItem`): matched on its name and its command. */
export interface ScriptLike { id: string; display: string; command: string; cwd: string }

export const rankScripts = <T extends ScriptLike>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] =>
  fuzzyFilter(query, items, (s) => `${s.display} ${s.command}`);

export const rankCommands = <T extends { title: string; category: string }>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] =>
  fuzzyFilter(query, items, (c) => `${c.title} ${c.category}`);

export const rankProjects = <T extends { name: string; path: string }>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] =>
  fuzzyFilter(query, items, (p) => `${p.name} ${p.path}`);

/** The command a script runs, split as the mockup shows it: the tool and its verb, then its arguments (greyed). */
export function splitCommand(command: string): [string, string] {
  const words = command.split(" ");
  const head = words.slice(0, 2).join(" ");
  return [head, command.slice(head.length).trim()];
}
