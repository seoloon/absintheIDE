// « Corriger avec l'agent » (conception phase 4 §10): the prompt sent to a session for some diagnostics, and the
// session it goes to. Pure: the lines of the files are given.
import { diagnosticText, type LocatedDiagnostic } from "../lsp/diagnosticText.ts";
import type { ContentBlock } from "./conversation.ts";
import type { SessionInfo } from "./agentsStore.ts";
import { tr, trn } from "../lib/i18n.ts";

export const MAX_PROBLEMS = 200;
export const MAX_LINES = 2000;
const CONTEXT = 10;

/** The line ranges (1-based, both ends included) around each problem of a file, merged when they touch or overlap. */
function windows(lines: number[], total: number): [number, number][] {
  const out: [number, number][] = [];
  for (const n of [...lines].sort((a, b) => a - b)) {
    const from = Math.max(1, n + 1 - CONTEXT), to = Math.min(total, n + 1 + CONTEXT);
    const last = out[out.length - 1];
    if (last && from <= last[1] + 1) last[1] = Math.max(last[1], to);
    else out.push([from, to]);
  }
  return out;
}

/** The instruction, `diagnosticText` of the problems, then ±10 numbered lines around each as a code block per file;
 * at most 200 problems and 2 000 lines of context (the rest is counted: « … et n autres »). */
export function buildFixPrompt(diagnostics: readonly LocatedDiagnostic[], root: string, linesOf: (path: string) => string[]): ContentBlock[] {
  const sent = diagnostics.slice(0, MAX_PROBLEMS);
  const more = diagnostics.length - sent.length;
  let budget = MAX_LINES;
  const blocks: string[] = [];
  const paths = [...new Set(sent.map((d) => d.path))].sort();
  for (const path of paths) {
    const lines = linesOf(path);
    const parts: string[] = [];
    for (const [from, to] of windows(sent.filter((d) => d.path === path).map((d) => d.diagnostic.range.start.line), lines.length)) {
      const end = Math.min(to, from + budget - 1);
      if (end < from) break;
      parts.push(lines.slice(from - 1, end).map((l, i) => `${String(from + i).padStart(4)}  ${l}`).join("\n"));
      budget -= end - from + 1;
    }
    if (parts.length) {
      const shown = diagnosticText({ path, diagnostic: sent.find((d) => d.path === path)!.diagnostic }, root).replace(/:\d+:\d+:.*$/s, "");
      blocks.push(`${shown}\n\`\`\`\n${parts.join("\n  …\n")}\n\`\`\``);
    }
  }
  const head = tr("fixWithAgent.fix_these_problems_changing_as", { value: diagnosticText(sent, root), value2: more > 0 ? `\n${trn("fixWithAgent.more", more)}` : "" });
  return [{ type: "text", text: [head, ...blocks].join("\n\n") }];
}

/** The session a fix goes to: the project's open session that is ready (the one shown first), else none (a new one). */
export const targetSession = (sessions: readonly SessionInfo[], project: string, shown?: string): SessionInfo | undefined => {
  const ready = sessions.filter((s) => s.project === project && s.state.state === "ready");
  return ready.find((s) => s.id === shown) ?? ready[ready.length - 1];
};
