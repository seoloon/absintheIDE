import { useEffect, useRef, useState } from "react";
import { ArrowUp, AtSign, CircleAlert, FileText, Hash, Shield, Square, TextSelect, X } from "lucide-react";
import { DropdownMenu, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { baseName, relativePath, uriToPath } from "../lib/paths";
import { textMenu } from "../lib/textMenu";
import { Tooltip } from "../lib/Tooltip";
import { subscribeEditorStatus } from "../editor/editorStatus";
import { diagnosticsStore } from "../lsp/clients";
import { diagnosticText } from "../lsp/diagnosticText";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { withAgentErrors } from "./actions";
import { agentName, takeCompose, useComposeRequest, type SessionInfo, type SessionMode } from "./agentsStore";
import { chipLabel, commandAt, mentionAt, PATH_DRAG, promptBlocks, sameChip, type Chip } from "./contextChips";
import type { AvailableCommand } from "./conversation";
import { tr } from "../lib/i18n.ts";

/** French names of the modes agents announce (Claude Code's ids); others keep the agent's name. */
const MODE_LABEL: Record<string, string> = { default: tr("composer.ask_before_writing"), acceptEdits: tr("composer.accept_edits"), plan: tr("composer.plan_only") };
/** Modes that skip the permission requests, so the IDE's rules (preflight F31): never offered. */
const HIDDEN_MODES = ["bypassPermissions"];
export const modeLabel = (m: SessionMode) => MODE_LABEL[m.id] ?? m.name;

/** The file and selection of the editor the user last worked in (this window), as chips. */
export type EditorContext = () => Chip[];

/** Each session's draft, kept while this window lives. */
const drafts = new Map<string, { text: string; chips: Chip[] }>();

/** One of the `@` / `/` list's items. */
interface Item { key: string; label: string; detail?: string; icon: typeof FileText; pick: () => void }

/** « Demander à Claude Code… » (jet-01 Main): context chips (the current file and selection, follow the editor;
 * removable), `@` (files of the palette's index, symbols, « sélection », « problèmes du fichier »), `/` (the agent's
 * commands), a dropped file of the explorer, the mode (`Maj+Tab` in the field, or its selector), `Entrée` sends,
 * `Maj+Entrée` a new line, `Échap` leaves the field (to the mode selector). While a turn runs, « Arrêter ». */
export function Composer({ session, commands, editorContext }: { session: SessionInfo; commands: AvailableCommand[]; editorContext: EditorContext }) {
  const { windowLabel, workspace } = useWorkbench();
  const root = workspace.root;
  const dialogs = useDialogs();
  const fail = useFail();
  const label = useShortcutLabel();
  const menu = useContextMenu();
  const field = useRef<HTMLTextAreaElement>(null);
  const modeButton = useRef<HTMLButtonElement>(null);
  const [text, setText] = useState(() => drafts.get(session.id)?.text ?? "");
  const [chips, setChips] = useState<Chip[]>(() => drafts.get(session.id)?.chips ?? []);
  // The draft stays with its session when another tab is shown (the composer is keyed by session).
  useEffect(() => {
    if (text || chips.length) drafts.set(session.id, { text, chips });
    else drafts.delete(session.id);
  }, [session.id, text, chips]);
  const [auto, setAuto] = useState<Chip[]>([]);
  const [dismissed, setDismissed] = useState<Chip[]>([]);
  const [items, setItems] = useState<Item[]>([]);
  const [pick, setPick] = useState(0);
  const [sending, setSending] = useState(false);
  const agent = agentName(session.agent);
  const inTurn = ["starting", "running", "permission"].includes(session.state.state);
  const modes = (session.modes?.availableModes ?? []).filter((m) => !HIDDEN_MODES.includes(m.id));
  const mode = modes.find((m) => m.id === session.modes?.currentModeId);
  const shown = [...auto.filter((a) => !dismissed.some((d) => sameChip(a, d)) && !chips.some((c) => sameChip(a, c))), ...chips];

  // Grows with its lines, up to about ten; back to one line once sent.
  useEffect(() => {
    const f = field.current;
    if (!f) return;
    f.style.height = "auto";
    f.style.height = `${Math.min(f.scrollHeight, 200)}px`;
  }, [text]);

  const refreshAuto = () => setAuto((old) => {
    const next = editorContext();
    return next.length === old.length && next.every((c, i) => sameChip(c, old[i])) ? old : next;
  });
  useEffect(refreshAuto, [session.id]);
  // The chips follow the editor's file and selection as the user works in it.
  useEffect(() => subscribeEditorStatus(refreshAuto), []);

  // « Demander à l’agent », « Citer dans la réponse »: chips and text added, the field focused.
  // A request made before this composer mounted (the panel was opening) is taken too.
  const pending = useComposeRequest();
  useEffect(() => {
    const request = takeCompose();
    if (!request) return;
    setChips((cs) => [...cs, ...request.chips.filter((c) => !cs.some((x) => sameChip(x, c)))]);
    if (request.text) setText((t) => (t ? `${t}\n${request.text}` : request.text));
    refreshAuto();
    field.current?.focus();
  }, [pending]);

  const add = (c: Chip) => setChips((cs) => (cs.some((x) => sameChip(x, c)) ? cs : [...cs, c]));
  const remove = (c: Chip) => {
    setChips((cs) => cs.filter((x) => !sameChip(x, c)));
    setDismissed((ds) => [...ds, c]);
  };
  /** Replaces the word being typed (from `start`) with `by`. */
  const replaceWord = (start: number, by: string) => {
    const cursor = field.current?.selectionStart ?? text.length;
    setText(text.slice(0, start) + by + text.slice(cursor));
    setItems([]);
    requestAnimationFrame(() => field.current?.setSelectionRange(start + by.length, start + by.length));
  };

  // The `@` and `/` lists, for what is typed at the cursor. Files at once, symbols a moment later (servers are slower).
  const query = useRef(0);
  const suggest = (value: string, cursor: number) => {
    const n = ++query.current;
    const cmd = commandAt(value, cursor);
    if (cmd) {
      setItems(commands.filter((c) => c.name.toLowerCase().startsWith(cmd.query.toLowerCase())).slice(0, 8).map((c) => ({
        key: c.name, label: `/${c.name}`, detail: c.description, icon: Hash, pick: () => replaceWord(0, `/${c.name} `),
      })));
      setPick(0);
      return;
    }
    const m = mentionAt(value, cursor);
    if (!m) return setItems([]);
    const context = editorContext();
    const file = context.find((c) => c.kind === "file")?.path;
    const selection = context.find((c) => c.kind === "selection");
    const problems = file ? [...diagnosticsStore].filter(([uri]) => uriToPath(uri) === file).flatMap(([, byServer]) => [...byServer.values()].flat()) : [];
    const q = m.query.toLowerCase();
    const fixed: Item[] = [
      ...(selection && tr("composer.selection").startsWith(q) ? [{ key: "sel", label: tr("composer.selection"), detail: chipLabel(selection), icon: TextSelect, pick: () => { add(selection); replaceWord(m.start, ""); } }] : []),
      ...(file && problems.length && tr("composer.file_problems").startsWith(q) ? [{
        key: "pb", label: tr("composer.file_problems"), detail: `${problems.length} · ${baseName(file)}`, icon: CircleAlert,
        pick: () => { add({ kind: "problems", path: file, text: diagnosticText(problems.map((diagnostic) => ({ path: file, diagnostic })), root) }); replaceWord(m.start, ""); },
      }] : []),
    ];
    setItems(fixed);
    setPick(0);
    void core.paletteFiles(windowLabel, m.query, 8).then((hits) => {
      if (n !== query.current) return;
      const files = hits.map((h) => ({ key: h.path, label: baseName(h.path), detail: relativePath(h.path, root), icon: FileText, pick: () => { add({ kind: "file", path: h.path }); replaceWord(m.start, ""); } }));
      setItems((now) => [...fixed, ...files, ...now.filter((i) => i.key.startsWith("sym:"))]);
    }, () => {});
    if (m.query.length < 2) return;
    setTimeout(() => {
      if (n !== query.current) return;
      void core.lspWorkspaceSymbols(windowLabel, m.query).then((symbols) => {
        if (n !== query.current) return;
        const found = symbols.slice(0, 6).map((s) => ({
          key: `sym:${s.path}:${s.name}:${s.range.start.line}`, label: s.name, detail: relativePath(s.path, root).replace(/\\/g, "/"), icon: AtSign,
          pick: () => { add({ kind: "symbol", path: s.path, name: s.name, line: s.range.start.line + 1 }); replaceWord(m.start, ""); },
        }));
        setItems((now) => [...now.filter((i) => !i.key.startsWith("sym:")), ...found]);
      }, () => {});
    }, 150);
  };

  const send = async () => {
    // The automatic chips alone (the current file) are not a message: text or a chip the user added is.
    if ((!text.trim() && !chips.length) || inTurn || sending) return;
    const blocks = promptBlocks(text, shown, root);
    setSending(true);
    const done = await withAgentErrors(dialogs, workspace.id, () => core.sessionPrompt(session.id, blocks).then(() => true));
    setSending(false);
    if (done) {
      // Here too: switched to another tab meanwhile, this composer is gone and its effect would not run.
      drafts.delete(session.id);
      setText("");
      setChips([]);
      setDismissed([]);
      setItems([]);
    }
  };

  const setMode = (id: string) => void core.sessionSetMode(session.id, id).catch((e) => fail((e as { message?: string })?.message ?? e));
  const nextMode = () => {
    if (!modes.length) return;
    const i = modes.findIndex((m) => m.id === mode?.id);
    setMode(modes[(i + 1) % modes.length].id);
  };
  const cancel = () => void core.sessionCancel(session.id).catch((e) => fail((e as { message?: string })?.message ?? e));

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (items.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      setPick((p) => (p + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
    } else if (items.length && (e.key === "Enter" || e.key === "Tab") && !e.shiftKey) {
      e.preventDefault();
      items[pick]?.pick();
    } else if (e.key === "Enter" && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey) {
      e.preventDefault();
      void send();
    } else if (e.key === "Tab" && e.shiftKey && !e.ctrlKey && !e.altKey) {
      if (!modes.length) return;
      e.preventDefault();
      nextMode();
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (items.length) setItems([]);
      else if (modeButton.current) modeButton.current.focus();
      else field.current?.blur();
    }
  };

  const modeItems: MenuEntry[] = modes.map((m) => ({ type: "checkbox-item", key: m.id, label: modeLabel(m), checked: m.id === mode?.id, onSelect: () => setMode(m.id) }));
  const iconButton = "flex size-7 shrink-0 items-center justify-center rounded-lg";
  return (
    <div className="shrink-0 border-t border-border p-2.5">
      <div
        className="relative flex flex-col gap-2 rounded-[12px] border border-border bg-surface-raised py-2 pl-3 pr-2 focus-within:border-[color-mix(in_srgb,var(--color-accent)_50%,var(--color-border))]"
        onDragOver={(e) => { if (e.dataTransfer.types.includes(PATH_DRAG)) { e.preventDefault(); e.dataTransfer.dropEffect = "copy"; } }}
        onDrop={(e) => {
          const path = e.dataTransfer.getData(PATH_DRAG);
          if (!path) return;
          e.preventDefault();
          add({ kind: "file", path });
          field.current?.focus();
        }}
      >
        {shown.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {shown.map((c) => {
              const type = c.kind === "file" ? fileType(baseName(c.path)) : null;
              return (
                <span key={JSON.stringify(c)} title={c.kind === "symbol" ? `${relativePath(c.path, root)}:${c.line}` : relativePath(c.path, root)} className="group inline-flex h-[22px] items-center gap-[5px] whitespace-nowrap rounded-[6px] border border-border bg-surface-raised px-2 text-[11px] text-text-muted">
                  {type && <span className="font-mono text-[9px]" style={{ color: type.color }}>{type.label}</span>}
                  {chipLabel(c)}
                  <button type="button" aria-label={tr("composer.remove", { value: chipLabel(c) })} onClick={() => remove(c)} className="-mr-1 hidden rounded-sm hover:text-text group-hover:inline-flex group-focus-within:inline-flex focus:inline-flex">
                    <X size={11} strokeWidth={2} />
                  </button>
                </span>
              );
            })}
          </div>
        )}
        <label htmlFor={`agent-input-${session.id}`} className="sr-only">{tr("composer.message_for")}{" "}{agent}</label>
        <textarea
          id={`agent-input-${session.id}`}
          ref={field}
          rows={1}
          value={text}
          placeholder={tr("composer.ask", { agent })}
          onFocus={refreshAuto}
          onChange={(e) => {
            setText(e.target.value);
            suggest(e.target.value, e.target.selectionStart);
          }}
          onKeyDown={onKeyDown}
          onBlur={() => setTimeout(() => setItems([]), 150)}
          onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); menu.open(e, textMenu(e.currentTarget, fail)); }}
          className="min-h-[22px] resize-none bg-transparent text-[13px] leading-[22px] text-text outline-none placeholder:text-text-muted"
        />
        {items.length > 0 && (
          <div role="listbox" aria-label="Suggestions" className="absolute bottom-full left-0 right-0 z-10 mb-1 flex max-h-64 flex-col overflow-y-auto rounded-lg border border-border bg-surface-raised p-1 shadow-float">
            {items.map((it, i) => (
              <button
                key={it.key}
                type="button"
                role="option"
                aria-selected={i === pick}
                onMouseDown={(e) => { e.preventDefault(); it.pick(); }}
                className={`flex h-7 shrink-0 items-center gap-2 rounded-[6px] px-2 text-left text-[12px] ${i === pick ? "bg-accent-muted text-text" : "text-text hover:bg-surface-hover"}`}
              >
                <it.icon size={13} strokeWidth={1.75} className="shrink-0 text-text-muted" />
                <span className="shrink-0">{it.label}</span>
                {it.detail && <span className="min-w-0 truncate text-[11px] text-text-muted">{it.detail}</span>}
              </button>
            ))}
          </div>
        )}
        <div className="flex items-center gap-1.5 text-[11.5px] text-text-muted">
          {modes.length > 0 && (
            <DropdownMenu
              items={modeItems}
              trigger={(open) => (
                <Tooltip label={tr("composer.permission_mode")} shortcut={`${tr("keys.shift")}+Tab`}>
                  <button ref={modeButton} type="button" onClick={open} className="inline-flex h-6 items-center gap-1.5 rounded-lg px-1.5 font-medium hover:bg-surface-hover hover:text-text">
                    <Shield size={14} strokeWidth={1.75} />{mode ? modeLabel(mode) : "Mode"}
                  </button>
                </Tooltip>
              )}
            />
          )}
          <span className="flex-1" />
          {inTurn ? (
            <Tooltip label={tr("composer.stop_the_turn")} shortcut={label("stopTask")}>
              <button type="button" aria-label={tr("composer.stop")} onClick={cancel} className={`${iconButton} border border-border bg-surface text-text hover:bg-surface-hover`}>
                <Square size={12} strokeWidth={2} fill="currentColor" />
              </button>
            </Tooltip>
          ) : (
            <Tooltip label={tr("composer.send")} shortcut={tr("keys.enter")}>
              <button type="button" aria-label={tr("composer.send")} disabled={sending || (!text.trim() && !chips.length)} onClick={() => void send()} className={`${iconButton} bg-accent text-bg disabled:opacity-50`}>
                <ArrowUp size={16} strokeWidth={2} />
              </button>
            </Tooltip>
          )}
        </div>
      </div>
      {menu.element}
    </div>
  );
}
