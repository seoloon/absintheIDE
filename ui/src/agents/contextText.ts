import type { SessionInfo } from "./agentsStore";

/** What a new session is told of an earlier one: its last messages (each cut), and the files it left to review. */
export function contextText(s: SessionInfo, blocks: readonly { kind: string; text?: string }[], files: readonly string[]): string {
  const said = blocks.filter((b) => (b.kind === "user" || b.kind === "agent") && b.text).slice(-20);
  let budget = 8000;
  const lines: string[] = [];
  for (const b of said.reverse()) {
    const text = (b.text ?? "").trim().slice(0, 1500);
    if (text.length > budget) break;
    budget -= text.length;
    lines.unshift(`${b.kind === "user" ? "Moi" : "Toi"} : ${text}`);
  }
  return [
    `Je reprends le travail d’une session précédente (« ${s.title} »). Voici la fin de sa conversation, pour contexte ; ne refais pas ce qui est fait.`,
    "", ...lines,
    ...(files.length ? ["", `Fichiers laissés à relire par cette session : ${files.join(", ")}.`] : []),
    "", "Dis-moi en une phrase où nous en sommes, puis attends ma consigne.",
  ].join("\n");
}
