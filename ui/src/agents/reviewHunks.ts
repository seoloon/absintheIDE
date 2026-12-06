import type { ProposalFile } from "../lib/core.ts";

export type Hunk = Extract<NonNullable<ProposalFile["proposal"]>, { kind: "text" }>["hunks"][number];

/** The core's block a diff block shows: the lines `start..end` (0-based, end excluded) of the user's text. An exact
 * match first, else the one the lines overlap or touch (an insertion has no lines of its own). */
export function hunkAt(hunks: Hunk[], start: number, end: number): Hunk | undefined {
  const exact = hunks.find((h) => h.userRange.start === start && h.userRange.end === end);
  if (exact) return exact;
  return hunks.find((h) => h.userRange.start <= end && start <= h.userRange.end);
}

