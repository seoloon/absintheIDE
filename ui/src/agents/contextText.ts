import type { SessionInfo } from "./agentsStore";
import { tr } from "../lib/i18n.ts";

/** What a new session is told of an earlier one: its last messages (each cut), and the files it left to review. */
export function contextText(s: SessionInfo, blocks: readonly { kind: string; text?: string }[], files: readonly string[]): string {
  const said = blocks.filter((b) => (b.kind === "user" || b.kind === "agent") && b.text).slice(-20);
  let budget = 8000;
  const lines: string[] = [];
  for (const b of said.reverse()) {
    const text = (b.text ?? "").trim().slice(0, 1500);
    if (text.length > budget) break;
    budget -= text.length;
    lines.unshift(`${b.kind === "user" ? tr("contextText.me") : tr("contextText.you")} : ${text}`);
  }
  return [
    tr("contextText.i_am_resuming_the_work", { title: s.title }),
    "", ...lines,
    ...(files.length ? ["", tr("contextText.files_this_session_left_to", { value: files.join(", ") })] : []),
    "", tr("contextText.tell_me_in_one_sentence"),
  ].join("\n");
}
