import type { LspDiagnostic } from "./diagnostics.ts";
import { isUnder, severityOf, type Severity } from "./problems.ts";
import { tr } from "../lib/i18n.ts";

/** A diagnostic of a file; `line`: the text of its first line, to copy « avec le code ». */
export interface LocatedDiagnostic { path: string; diagnostic: LspDiagnostic; line?: string }

const SEVERITY: Record<Severity, string> = { error: tr("severity.error"), warning: tr("severity.warning"), info: "info" };

/** The one copy format of diagnostics (menus, error card; Phase 4 sends it to the agent):
 * `src/main.rs:12:5: erreur[E0308] (rustc) message`, one line each, sorted by file then position. */
export function diagnosticText(d: LocatedDiagnostic | readonly LocatedDiagnostic[], root: string): string {
  const all = Array.isArray(d) ? [...d] : [d as LocatedDiagnostic];
  const start = (x: LocatedDiagnostic) => x.diagnostic.range.start;
  all.sort((a, b) => a.path.localeCompare(b.path) || start(a).line - start(b).line || start(a).character - start(b).character);
  return all.map((x) => {
    const { code, source, message } = x.diagnostic;
    const path = isUnder(x.path, root) && x.path !== root ? x.path.slice(root.length).replace(/^[\\/]/, "").replace(/\\/g, "/") : x.path;
    const text = `${path}:${start(x).line + 1}:${start(x).character + 1}: ${SEVERITY[severityOf(x.diagnostic)]}`
      + `${code != null && code !== "" ? `[${code}]` : ""}${source ? ` (${source})` : ""} ${message.trim().replace(/\s*\n\s*/g, " · ")}`;
    return x.line == null ? text : `${text}\n    ${x.line.trim()}`;
  }).join("\n");
}
