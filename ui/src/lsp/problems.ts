import type { FileDiagnostics, LspDiagnostic } from "./diagnostics.ts";
import { uriToPath } from "../lib/paths.ts";

export type Severity = "error" | "warning" | "info";
export interface Problem { server: string; diagnostic: LspDiagnostic; severity: Severity }
export interface ProblemFile { uri: string; path: string; problems: Problem[] }
export interface ProblemFilter { error: boolean; warning: boolean; info: boolean; text: string }
/** Every file's diagnostics, by server (the window's store, see clients.ts). */
export type DiagnosticsStore = ReadonlyMap<string, FileDiagnostics>;

/** LSP severity: 1 error, 2 warning, 3 information, 4 hint (shown with the infos); none = error. */
export const severityOf = (d: LspDiagnostic): Severity => (d.severity === 2 ? "warning" : (d.severity ?? 1) >= 3 ? "info" : "error");

/** `path` is `root` or inside it (not a sibling that only shares its prefix). */
export const isUnder = (path: string, root: string) => path === root || path.startsWith(root.endsWith("\\") || root.endsWith("/") ? root : root + (root.includes("\\") ? "\\" : "/"));

/** The files of `root` that have problems, each with its own sorted by position. */
function projectFiles(store: DiagnosticsStore, root: string): ProblemFile[] {
  const files: ProblemFile[] = [];
  for (const [uri, byServer] of store) {
    const path = uriToPath(uri);
    if (!isUnder(path, root)) continue;
    const problems = [...byServer].flatMap(([server, list]) => list.map((diagnostic) => ({ server, diagnostic, severity: severityOf(diagnostic) })));
    problems.sort((a, b) => a.diagnostic.range.start.line - b.diagnostic.range.start.line || a.diagnostic.range.start.character - b.diagnostic.range.start.character);
    if (problems.length) files.push({ uri, path, problems });
  }
  return files.sort((a, b) => a.path.localeCompare(b.path));
}

/** « Problèmes »: the project's files and their problems, kept by severity and by text (message, code,
 * source or file path, case ignored); files left without problems are dropped. */
export function groupProblems(store: DiagnosticsStore, root: string, filter: ProblemFilter): ProblemFile[] {
  const text = filter.text.trim().toLowerCase();
  return projectFiles(store, root).flatMap((f) => {
    const inPath = f.path.toLowerCase().includes(text);
    const problems = f.problems.filter((p) => filter[p.severity]
      && (inPath || [p.diagnostic.message, p.diagnostic.code, p.diagnostic.source].some((s) => s != null && String(s).toLowerCase().includes(text))));
    return problems.length ? [{ ...f, problems }] : [];
  });
}

export function countProblems(store: DiagnosticsStore, root: string): Record<Severity, number> {
  const counts = { error: 0, warning: 0, info: 0 };
  for (const f of projectFiles(store, root)) for (const p of f.problems) counts[p.severity]++;
  return counts;
}

/** Explorer counters: errors of each file, and of each folder up to `root` (included). */
export function errorCounts(store: DiagnosticsStore, root: string): Map<string, number> {
  const counts = new Map<string, number>();
  for (const f of projectFiles(store, root)) {
    const n = f.problems.filter((p) => p.severity === "error").length;
    if (!n) continue;
    let path = f.path;
    for (;;) {
      counts.set(path, (counts.get(path) ?? 0) + n);
      if (path.length <= root.length) break;
      path = path.slice(0, Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")));
    }
  }
  return counts;
}
