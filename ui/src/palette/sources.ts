import { fuzzyFilter, type FuzzyMatch } from "../commands/fuzzy.ts";
import { tr } from "../lib/i18n.ts";

// What the palette lists for what is typed (pure: tested). Prefixes: `>` commands, `@` symbols, `:` line.

export type Tab = "all" | "files" | "commands" | "scripts" | "symbols" | "projects" | "agents";
export type Source = "scripts" | "commands" | "files" | "symbols" | "projects" | "agents" | "line";

export const TABS: { id: Tab; label: string }[] = [
  { id: "all", label: tr("sources.all") }, { id: "files", label: tr("sources.files") }, { id: "commands", label: tr("sources.commands") },
  { id: "scripts", label: "Scripts" }, { id: "symbols", label: tr("sources.symbols") }, { id: "projects", label: tr("sources.projects") }, { id: "agents", label: "Agents" },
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
const PREFIXES: Record<string, Tab> = { ">": "commands", "@": "symbols", "#": "agents" };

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
export interface ScriptLike { id: string; display: string; command: string; cwd: string; source?: string }

/** At an equal score, the project's own tasks (`run.toml`, Cargo, Tauri, uv) before the package scripts, taking each
 * source in turn: « Tout » shows three, not three `pnpm run test` of as many folders (jet-01: `cargo test -p …`,
 * `pnpm test`, `cargo bench …`). */
const SOURCE_ORDER = ["run", "cargo", "tauri", "uv", "packageJson"];

export function rankScripts<T extends ScriptLike>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] {
  const hits = fuzzyFilter(query, items, (s) => `${s.display} ${s.command}`);
  const turn = new Map<string, number>();
  const keyed = hits.map((h, i) => {
    const source = h.item.source ?? "";
    const k = `${h.score} ${source}`;
    const n = turn.get(k) ?? 0;
    turn.set(k, n + 1);
    return { h, i, n, rank: SOURCE_ORDER.indexOf(source) };
  });
  keyed.sort((a, b) => b.h.score - a.h.score || a.n - b.n || a.rank - b.rank || a.i - b.i);
  return keyed.map((k) => k.h);
}

/** The score a command needs: each word of the query found from a word's start, its letters mostly together (half the
 * bonuses of a whole-word match). Weaker fuzzy matches (`test` in « Fermer tous les onglets ») are left out. */
export const minCommandScore = (query: string): number =>
  query.split(" ").filter(Boolean).reduce((n, w) => n + 16 * w.length + 5 * (w.length + 1), 0);

export const rankCommands = <T extends { title: string; category: string }>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] =>
  fuzzyFilter(query, items, (c) => `${c.title} ${c.category}`).filter((h) => h.score >= minCommandScore(query));

/** Recent projects by name; by path only when the name does not match, and then each word as typed (`test` is not
 * found in `…\Temp\…`). */
export function rankProjects<T extends { name: string; path: string }>(query: string, items: readonly T[]): ({ item: T } & FuzzyMatch)[] {
  const byName = fuzzyFilter(query, items, (p) => p.name);
  const words = query.toLowerCase().split(" ").filter(Boolean);
  const byPath = items.filter((p) => !byName.some((h) => h.item === p) && words.every((w) => p.path.toLowerCase().includes(w)));
  return [...byName, ...byPath.map((item) => ({ item, score: 0, positions: [] }))];
}

/** The command a script runs, split as the mockup shows it: the tool and its verb, then its arguments (greyed). */
export function splitCommand(command: string): [string, string] {
  const words = command.split(" ");
  const head = words.slice(0, 2).join(" ");
  return [head, command.slice(head.length).trim()];
}
