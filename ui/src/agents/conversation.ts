// A session's conversation as the panel shows it (conception phase 4 §10), made of the core's journal entries
// (`absinthe_agents::session::Entry`, each with its `seq`): message chunks merged into blocks, tool calls updated in
// place by their id, the current plan, mode and commands. Only the last MAX_BLOCKS blocks stay in memory; older ones
// are read again with `session_history` when the list scrolls up. Pure: tested.

/** ACP content (`text`, `resource_link`, anything else kept as received). */
export interface ContentBlock { type: string; text?: string; uri?: string; name?: string }
export interface ToolLocation { path: string; line?: number }
/** ACP tool call content: `content` (a block), `diff` (`oldText: null`: a new file), `terminal`. */
export type ToolContent =
  | { type: "content"; content: ContentBlock }
  | { type: "diff"; path: string; oldText: string | null; newText: string }
  | { type: "terminal"; terminalId: string };
export type ToolKind = "read" | "edit" | "delete" | "move" | "search" | "execute" | "think" | "fetch" | "switch_mode" | "other";
export type ToolStatus = "pending" | "in_progress" | "completed" | "failed" | "other";
export interface ToolCall {
  toolCallId: string; title?: string; kind?: ToolKind; status?: ToolStatus;
  content?: ToolContent[]; locations?: ToolLocation[]; rawInput?: unknown; rawOutput?: unknown;
}
export interface PlanEntry { content: string; priority: string; status: string }
export interface AvailableCommand { name: string; description: string }

/** A journal line (live or read back). `event.data` is the ACP payload as relayed. */
export type Entry =
  | { type: "event"; seq: number; event: { kind: string; data?: unknown } }
  | { type: "user"; seq: number; blocks: ContentBlock[] }
  | { type: "decision"; seq: number; request: unknown; title: string | null; verdict: "always" | "ask" | "never"; rule: string | null; byUser: boolean }
  | { type: "note"; seq: number; text: string }
  /** The journal's cap folded these many entries into one line. */
  | { type: "older"; seq: number; count: number };

export type Block =
  | { kind: "user" | "agent" | "thought"; seq: number; text: string; links: ContentBlock[] }
  | { kind: "tool"; seq: number; id: string; title: string; toolKind: ToolKind; status: ToolStatus; locations: ToolLocation[]; content: ToolContent[]; rawInput?: unknown }
  | { kind: "decision"; seq: number; title: string | null; verdict: "always" | "ask" | "never"; rule: string | null; byUser: boolean }
  | { kind: "note"; seq: number; text: string }
  /** A turn that ended otherwise than normally, or the agent's process that ended. */
  | { kind: "end"; seq: number; text: string }
  | { kind: "older"; seq: number; count: number };

export interface Conversation {
  blocks: Block[];
  plan: PlanEntry[];
  mode: string | null;
  commands: AvailableCommand[];
  /** The newest entry taken (later entries only are added). */
  lastSeq: number;
  /** The oldest entry taken: `session_history(before)` reads what came before. */
  firstSeq: number | null;
  /** The journal may hold entries before `firstSeq`. */
  older: boolean;
}

export const MAX_BLOCKS = 500;
export const EMPTY: Conversation = { blocks: [], plan: [], mode: null, commands: [], lastSeq: -1, firstSeq: null, older: false };

const STOPS: Record<string, string> = {
  cancelled: "Tour arrêté.",
  max_tokens: "Tour interrompu : limite de jetons atteinte.",
  max_turn_requests: "Tour interrompu : nombre maximal de requêtes atteint.",
  refusal: "L’agent a refusé de poursuivre.",
};

const textOf = (blocks: ContentBlock[] | undefined) => (blocks ?? []).filter((b) => b.type === "text").map((b) => b.text ?? "").join("");
const linksOf = (blocks: ContentBlock[] | undefined) => (blocks ?? []).filter((b) => b.type !== "text");

function toolBlock(seq: number, prev: Extract<Block, { kind: "tool" }> | undefined, t: ToolCall): Extract<Block, { kind: "tool" }> {
  return {
    kind: "tool", seq: prev?.seq ?? seq, id: t.toolCallId,
    title: t.title ?? prev?.title ?? "", toolKind: t.kind ?? prev?.toolKind ?? "other", status: t.status ?? prev?.status ?? "pending",
    locations: t.locations ?? prev?.locations ?? [], content: t.content ?? prev?.content ?? [], rawInput: t.rawInput ?? prev?.rawInput,
  };
}

/** `c` with `entries` (in order) added; an entry already taken (same or earlier `seq`) is skipped, but a message chunk
 * of the last message (same `seq`) is appended to it. */
export function addEntries(c: Conversation, entries: readonly Entry[]): Conversation {
  if (!entries.length) return c;
  const blocks = c.blocks.slice();
  let { plan, mode, commands, lastSeq, firstSeq, older } = c;
  for (const e of entries) {
    const last = blocks[blocks.length - 1];
    const message = e.type === "event" && e.event.kind === "message" ? (e.event.data as { role: "user" | "agent" | "thought"; blocks: ContentBlock[] }) : null;
    if (message && e.seq === lastSeq && last?.seq === e.seq && last.kind === message.role) {
      blocks[blocks.length - 1] = { ...last, text: last.text + textOf(message.blocks), links: [...last.links, ...linksOf(message.blocks)] };
      continue;
    }
    if (e.seq <= lastSeq) continue;
    lastSeq = e.seq;
    if (firstSeq === null) firstSeq = e.seq;
    switch (e.type) {
      case "user":
        blocks.push({ kind: "user", seq: e.seq, text: textOf(e.blocks), links: linksOf(e.blocks) });
        break;
      case "decision":
        blocks.push({ kind: "decision", seq: e.seq, title: e.title, verdict: e.verdict, rule: e.rule, byUser: e.byUser });
        break;
      case "note":
        blocks.push({ kind: "note", seq: e.seq, text: e.text });
        break;
      case "older":
        // The journal's first line: nothing readable before it.
        blocks.push({ kind: "older", seq: e.seq, count: e.count });
        break;
      case "event": {
        const d = e.event.data;
        switch (e.event.kind) {
          case "message":
            blocks.push({ kind: message!.role, seq: e.seq, text: textOf(message!.blocks), links: linksOf(message!.blocks) });
            break;
          case "toolCall":
          case "toolCallUpdate": {
            const t = d as ToolCall;
            let at = blocks.length - 1;
            while (at >= 0 && !(blocks[at].kind === "tool" && (blocks[at] as { id: string }).id === t.toolCallId)) at--;
            const block = toolBlock(e.seq, at >= 0 ? (blocks[at] as Extract<Block, { kind: "tool" }>) : undefined, t);
            if (at >= 0) blocks[at] = block;
            else blocks.push(block);
            break;
          }
          case "plan":
            plan = d as PlanEntry[];
            break;
          case "mode":
            mode = d as string;
            break;
          case "commands":
            commands = d as AvailableCommand[];
            break;
          case "finished":
            if (STOPS[d as string]) blocks.push({ kind: "end", seq: e.seq, text: STOPS[d as string] });
            break;
          case "exited": {
            const { code } = d as { code: number | null };
            blocks.push({ kind: "end", seq: e.seq, text: `Le processus de l’agent s’est arrêté${code != null ? ` (code ${code})` : ""}.` });
            break;
          }
          // `permissionRequest`: the card comes from the session's pending permissions (every window of the
          // project, answered or not); `raw`, `stderr`: not shown here.
        }
      }
    }
  }
  if (blocks.length > MAX_BLOCKS) {
    blocks.splice(0, blocks.length - MAX_BLOCKS);
    older = true;
    firstSeq = blocks[0].seq;
  }
  return { blocks, plan, mode, commands, lastSeq, firstSeq, older };
}

/** `c` with an older page of the journal (`lines`, read with `limit`) before it. */
export function prependHistory(c: Conversation, lines: readonly Entry[], limit: number): Conversation {
  const head = addEntries(EMPTY, lines);
  return {
    ...c,
    blocks: [...head.blocks, ...c.blocks],
    plan: c.plan.length ? c.plan : head.plan,
    firstSeq: head.firstSeq ?? c.firstSeq,
    older: lines.length >= limit && lines[0].type !== "older",
  };
}
