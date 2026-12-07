// The window's « Rechercher »: the query, and the results of its latest search as the core sends them (`searchResults`
// batches, every 50 ms). One project per window: one store per window.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { tr, trn } from "../lib/i18n.ts";

/** `absinthe_search::LineMatch`: 0-based line, its text (cut at 2 000 characters), matches in UTF-16 units. */
export interface LineMatch { line: number; text: string; ranges: [number, number][] }
/** `path`: absolute. */
export interface FileMatches { path: string; matches: LineMatch[] }
export interface Query {
  pattern: string; regex: boolean; caseSensitive: boolean; wholeWord: boolean;
  include: string[]; exclude: string[]; includeIgnored: boolean; maxMatches: number;
}
export interface Results { id: number; files: FileMatches[]; fileCount: number; matchCount: number; done: boolean; truncated: boolean }
/** `error`: why the search stopped short (with `done`). */
export interface ResultsEvent { search: number; files: FileMatches[]; done: boolean; truncated: boolean; error?: string | null }

export const emptyResults: Results = { id: 0, files: [], fileCount: 0, matchCount: 0, done: true, truncated: false };
const fresh = (id: number): Results => ({ ...emptyResults, id, done: false });

/** `search_start` answered `id`: its results replace the shown ones (unless its first batch already did). */
export function started(r: Results, id: number): Results {
  return id > r.id ? fresh(id) : r;
}

const count = (f: FileMatches) => f.matches.reduce((n, m) => n + m.ranges.length, 0);

/** A batch of search `e.search`: an older search's is ignored; a newer one's (its id not answered yet) replaces. Files
 * stay sorted by path, so rows do not jump while results arrive. */
export function merge(r: Results, e: ResultsEvent): Results {
  if (e.search < r.id) return r;
  const base = e.search > r.id ? fresh(e.search) : r;
  const files = [...base.files];
  for (const f of e.files) {
    let [i, hi] = [0, files.length];
    while (i < hi) { const mid = (i + hi) >> 1; if (files[mid].path < f.path) i = mid + 1; else hi = mid; }
    files.splice(i, files[i]?.path === f.path ? 1 : 0, f);
  }
  return {
    id: base.id, files, fileCount: files.length, matchCount: files.reduce((n, f) => n + count(f), 0),
    // Done stays done: « Arrêter » marks it here, and the core never sends `done` for a cancelled search.
    done: e.done || base.done, truncated: base.truncated || e.truncated,
  };
}

/** A row of the result list: a file's header, or one of its lines (`match`). */
export interface ResultRow { file: FileMatches; match?: LineMatch }

/** The result list as rows, a folded file's lines left out (the list renders only the rows in view). */
export function rowsOf(files: readonly FileMatches[], folded: ReadonlySet<string>): ResultRow[] {
  const rows: ResultRow[] = [];
  for (const file of files) {
    rows.push({ file });
    if (!folded.has(file.path)) for (const match of file.matches) rows.push({ file, match });
  }
  return rows;
}

/** « 7 résultats dans 3 fichiers ». */
export function summaryText(r: Results): string {
  if (!r.matchCount) return tr("searchStore.no_result");
  return tr("searchStore.in", { results: trn("count.result", r.matchCount), files: trn("count.file", r.fileCount) });
}

/** Where a result line starts to be shown: its indentation dropped, and a long text before the first match cut (the
 * row then starts with « … ») so that the match is in view. */
export function snippetStart(text: string, first: number): number {
  const indent = text.length - text.trimStart().length;
  return first - indent > 40 ? first - 24 : Math.min(indent, first);
}

export interface SearchState {
  pattern: string; replace: string; regex: boolean; caseSensitive: boolean; wholeWord: boolean;
  include: string; exclude: string; includeIgnored: boolean;
  showReplace: boolean;
  results: Results;
  /** Why the core refused the query (bad regex or glob). */
  error: string | null;
  /** Grows when the field must take the focus (`Ctrl+Maj+F`). */
  focus: number;
}

/** Most matches a search reports (conception §4). */
export const MAX_MATCHES = 10_000;

let state: SearchState = {
  pattern: "", replace: "", regex: false, caseSensitive: false, wholeWord: false, include: "", exclude: "", includeIgnored: false,
  showReplace: false, results: emptyResults, error: null, focus: 0,
};
let windowLabel = "";
const listeners = new Set<() => void>();
const set = (patch: Partial<SearchState>) => { state = { ...state, ...patch }; for (const l of listeners) l(); };

export const useSearch = (): SearchState =>
  useSyncExternalStore((l) => { listeners.add(l); return () => void listeners.delete(l); }, () => state);
export const searchState = () => state;

const globs = (text: string) => text.split(",").map((g) => g.trim()).filter(Boolean);

/** The query the fields describe. */
export function currentQuery(s: SearchState = state): Query {
  return {
    pattern: s.pattern, regex: s.regex, caseSensitive: s.caseSensitive, wholeWord: s.wholeWord,
    include: globs(s.include), exclude: globs(s.exclude), includeIgnored: s.includeIgnored, maxMatches: MAX_MATCHES,
  };
}

/** Searches again now (« Actualiser », a new option); an empty pattern clears the results. */
export async function runSearch(): Promise<void> {
  if (!windowLabel) return;
  try {
    const id = await invoke<number>("search_start", { window: windowLabel, query: currentQuery() });
    set({ results: started(state.results, id), error: null });
  } catch (e) {
    set({ error: String(e) });
  }
}

let timer: ReturnType<typeof setTimeout> | undefined;
/** Changes fields; the search runs again shortly after the last keystroke (each new one cancels the one before). */
export function setSearch(patch: Partial<SearchState>): void {
  set(patch);
  clearTimeout(timer);
  timer = setTimeout(() => void runSearch(), 120);
}

/** Changes fields that do not change what is searched (« Remplacer » and its folding). */
export const patchSearch = (patch: Pick<Partial<SearchState>, "replace" | "showReplace">): void => set(patch);

/** « Arrêter »: what was found stays. */
export function stopSearch(): void {
  const r = state.results;
  if (r.done) return;
  void invoke("search_cancel", { id: r.id }).catch(() => {});
  set({ results: { ...r, done: true } });
}

/** `Ctrl+Maj+F`: the editor's selection (one line) becomes the pattern; the field takes the focus. */
export function focusSearch(selection: string | null): void {
  if (selection && !selection.includes("\n") && selection !== state.pattern) setSearch({ pattern: selection, focus: state.focus + 1 });
  else set({ focus: state.focus + 1 });
}

/** Follows the core's `searchResults` events of window `label`. */
export function bindSearch(label: string): () => void {
  windowLabel = label;
  const off = listen<{ type: string } & ResultsEvent>("core", (e) => {
    if (e.payload.type !== "searchResults") return;
    const results = merge(state.results, e.payload);
    set(e.payload.error && results.id === e.payload.search ? { results, error: e.payload.error } : { results });
  }, { target: label });
  return () => void off.then((f) => f());
}
