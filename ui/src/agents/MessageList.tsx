import { memo, useCallback, useLayoutEffect, useRef, type ReactNode } from "react";
import { ChevronRight, Copy, Info, ShieldCheck, ShieldX, TextQuote } from "lucide-react";
import { useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { MarkdownText } from "@coresys/cscl-ui/markdown";
import { copyText, useFail } from "../lib/clipboard";
import { loadOlder, requestCompose, useAgents } from "./agentsStore";
import { commitAnswered, setCommitProposal, useCommitAsked } from "./commitMessage";
import { blockKey, type Block, type Conversation } from "./conversation";
import { ToolBlock } from "./ToolBlock";
import { tr, trn } from "../lib/i18n.ts";

type Message = Extract<Block, { kind: "user" | "agent" | "thought" }>;

/** Scrolled this close to the bottom, the list follows what comes in. */
const STICK = 40;

/** « autorisé par la règle `cargo check` », « refusé », « autorisé une fois »: how a permission was answered. */
function decisionText(b: Extract<Block, { kind: "decision" }>): ReactNode {
  const allowed = b.verdict === "always";
  const rule = b.rule && <code className="font-mono text-[11px]">{b.rule}</code>;
  const how = b.byUser
    ? allowed ? (rule ? <>{tr("messageList.allowed_for_this_project_rule")}{" "}{rule})</> : tr("messageList.allowed_once")) : tr("messageList.denied")
    : allowed ? <>{tr("messageList.allowed_by_rule")}{" "}{rule}</> : rule ? <>{tr("messageList.denied_by_rule")}{" "}{rule}</> : tr("messageList.denied_outside_the_session_copy");
  return <>{how}{b.title && <> · <span className="text-text">{b.title}</span></>}</>;
}

/** One block of the conversation; memoized, so Markdown is parsed again only when its text changes. */
const Row = memo(function Row({ b, openLocation, onMenu }: {
  b: Block; openLocation: (path: string, line?: number) => void; onMenu: (e: React.MouseEvent, b: Message) => void;
}) {
    switch (b.kind) {
      case "user":
        return (
          <div onContextMenu={(e) => onMenu(e, b)} className="max-w-[88%] self-end whitespace-pre-wrap rounded-[12px_12px_4px_12px] border border-border bg-surface-raised px-3 py-2">
            {b.text}
            {b.links.length > 0 && <div className="mt-1 flex flex-wrap gap-1">{b.links.map((l, j) => <span key={j} className="rounded-[6px] border border-border px-1.5 text-[11px] text-text-muted">{l.name ?? l.uri}</span>)}</div>}
          </div>
        );
      case "agent":
        return <div onContextMenu={(e) => onMenu(e, b)} className="flex min-w-0 flex-col gap-2 break-words text-text"><MarkdownText text={b.text} /></div>;
      case "thought":
        return (
          <details onContextMenu={(e) => onMenu(e, b)} className="group text-text-muted">
            <summary className="flex cursor-default list-none items-center gap-1 text-[11.5px] hover:text-text">
              <ChevronRight size={12} strokeWidth={1.75} className="transition-transform group-open:rotate-90" />{tr("messageList.thinking")}
            </summary>
            <div className="mt-1 flex flex-col gap-2 border-l-2 border-border pl-3 text-[12px]"><MarkdownText text={b.text} /></div>
          </details>
        );
      case "tool":
        return <ToolBlock tool={b} openLocation={openLocation} />;
      case "decision": {
        const Icon = b.verdict === "always" ? ShieldCheck : ShieldX;
        return <div className="flex items-center gap-1.5 text-[11.5px] text-text-muted"><Icon size={13} strokeWidth={1.75} className="shrink-0" /><span className="min-w-0 truncate">{decisionText(b)}</span></div>;
      }
      case "note":
      case "end":
        return <div className="flex items-start gap-1.5 text-[11.5px] text-text-muted"><Info size={13} strokeWidth={1.75} className="mt-0.5 shrink-0" /><span>{b.text}</span></div>;
      case "older":
        return <div className="text-center text-[11px] text-text-muted">{trn("count.older_message", b.count)}{" "}{tr("messageList.log_trimmed")}</div>;
    }
  });

/** A conversation (conception phase 4 §10): the user's messages on the right, the agent's Markdown (cscl-ui
 * `MarkdownText`: React elements, never HTML), thoughts folded, tool calls folded, the IDE's notes and the permissions
 * answered. `after`: the cards (proposals, permissions) at the end.
 * shortcut: rows are skipped by the browser while off screen (`content-visibility`) rather than windowed like the Git
 * history: blocks have any height, and at most MAX_BLOCKS stay in memory. Window them if 2 000 blocks are measured
 * under 60 fps. */
export function MessageList({ session, conversation, after, openLocation }: {
  session: string; conversation: Conversation; after: ReactNode; openLocation: (path: string, line?: number) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const stuck = useRef(true);
  const restore = useRef<number | null>(null);
  const menu = useContextMenu();
  const fail = useFail();
  const commitAskedAt = useCommitAsked(session);
  const running = useAgents().all.find((s) => s.id === session)?.state.state !== "ready";
  const lastAgent = [...conversation.blocks].reverse().find((b): b is Message => b.kind === "agent");

  // New content: follow it while at the bottom; an older page added on top: stay on what was shown.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (restore.current !== null) {
      el.scrollTop += el.scrollHeight - restore.current;
      restore.current = null;
    } else if (stuck.current) el.scrollTop = el.scrollHeight;
  });
  // The list or its content resized (window, field growing, a block measured or unfolded): still at the bottom.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const follow = new ResizeObserver(() => { if (stuck.current) el.scrollTop = el.scrollHeight; });
    follow.observe(el);
    follow.observe(el.firstElementChild!);
    return () => follow.disconnect();
  }, []);
  // Another session shown: its end.
  useLayoutEffect(() => { stuck.current = true; }, [session]);

  const onScroll = () => {
    const el = ref.current!;
    stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < STICK;
    if (el.scrollTop < 80 && conversation.older) {
      restore.current = el.scrollHeight;
      void loadOlder(session).catch(() => { restore.current = null; });
    }
  };

  const messageMenu = (e: React.MouseEvent, b: Message) => {
    const shown = (e.currentTarget as HTMLElement).innerText;
    const items: MenuEntry[] = [
      { type: "item", icon: Copy, key: "copy", label: tr("messageList.copy"), onSelect: () => void copyText(window.getSelection()?.toString() || shown, fail) },
      { type: "item", icon: Copy, key: "md", label: tr("messageList.copy_as_markdown"), onSelect: () => void copyText(b.text, fail) },
      { type: "item", icon: TextQuote, key: "quote", label: tr("messageList.quote_in_reply"), onSelect: () => requestCompose([], `${(window.getSelection()?.toString() || b.text).split("\n").map((l) => `> ${l}`).join("\n")}\n\n`) },
    ];
    menu.open(e, items);
  };

  // Stable callbacks: a row renders again only when its block changes (blocks keep their identity, `addEntries`).
  const latest = useRef({ openLocation, messageMenu });
  latest.current = { openLocation, messageMenu };
  const open = useCallback((path: string, line?: number) => latest.current.openLocation(path, line), []);
  const onMenu = useCallback((e: React.MouseEvent, b: Message) => latest.current.messageMenu(e, b), []);

  return (
    <div ref={ref} onScroll={onScroll} role="log" aria-label="Conversation" className="min-h-0 flex-1 overflow-y-auto">
      <div className="flex flex-col gap-3 p-3 text-[12.5px] leading-[1.55] [&>*]:[content-visibility:auto] [&>*]:[contain-intrinsic-size:auto_40px]">
        {conversation.blocks.map((b) => <Row key={blockKey(b)} b={b} openLocation={open} onMenu={onMenu} />)}
        {commitAskedAt !== null && lastAgent && lastAgent.seq > commitAskedAt && !running && <button type="button" onClick={() => { setCommitProposal(lastAgent.text); commitAnswered(session); }} className="inline-flex h-7 items-center self-start whitespace-nowrap rounded-md border border-border bg-surface-raised px-2.5 text-[12px] font-medium text-text hover:bg-surface-hover">{tr("messageList.use_as_commit_message")}</button>}
        {after}
      </div>
      {menu.element}
    </div>
  );
}
