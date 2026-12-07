import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { IDockviewPanelProps } from "dockview-react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, Copy, Eraser, RotateCw } from "lucide-react";
import { Button, DropdownMenu, useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore } from "../lib/core";
import { baseName } from "../lib/paths";
import { copyText, useFail } from "../lib/clipboard";
import { useWorkbench } from "../workbench/context";
import { GIT_OUTPUT } from "../git/gitStore";
import { useKeybindings } from "../workbench/shortcuts";
import { CONFIG, failure, projectServers, selectOutput, serverId, serverRoot, stateLabel, useOutputEntry, useServers } from "./ServerStatus";
import { tr } from "../lib/i18n.ts";

/** The « Sortie » entry of a `keybindings.json` the IDE could not use (entirely or in part). */
const KEYBINDINGS = "keybindings.json";
/** The agents' stderr, each line naming its session. */
export const AGENTS_OUTPUT = "Agents";
/** The IDE's own log (its end, read when chosen). */
export const IDE_OUTPUT = "Absinthe";

/** Like the core's log (256 KiB). */
const CAP = 256 * 1024;

/** `text` after `log`, minus what `log` already ends with: an event sent while the log was read may repeat it. */
export function appendNew(log: string, text: string): string {
  for (let k = Math.min(log.length, text.length); k > 0; k--) if (log.endsWith(text.slice(0, k))) return log + text.slice(k);
  return log + text;
}

/** One server's log as it grows: `lsp_log`, then the `lspLog` events; or the project's Git output (`git_output`, then
 * `gitLog`), or the agents' (`agents_output`, then `agentLog`). `clear` empties the view (not the core's log). */
function useServerLog(windowLabel: string, server: string | null): [string, () => void] {
  const [text, setText] = useState("");
  useEffect(() => {
    setText("");
    if (!server || server === CONFIG || server === KEYBINDINGS) return;
    if (server === IDE_OUTPUT) {
      let current = true;
      // Read again while it is the chosen output: the log is a file, nothing announces its lines.
      const read = () => void invoke<string>("logs_read").then((log) => current && setText(log), () => {});
      read();
      const timer = setInterval(read, 1000);
      return () => { current = false; clearInterval(timer); };
    }
    let alive = true;
    let early: string[] | null = []; // events received before the log itself
    const git = server === GIT_OUTPUT;
    const agents = server === AGENTS_OUTPUT;
    const off = onCore(windowLabel, (e) => {
      if (agents ? e.type !== "agentLog" : git ? e.type !== "gitLog" : e.type !== "lspLog" || e.server !== server) return;
      const text = (e as { text: string }).text;
      if (early) early.push(text);
      else setText((t) => (t + text).slice(-CAP));
    });
    void off.then(() => (agents ? core.agentsOutput() : git ? core.gitOutput(windowLabel) : core.lspLog(server))).then((log) => {
      if (!alive) return;
      setText(early!.reduce(appendNew, log).slice(-CAP));
      early = null;
    }, () => {});
    return () => { alive = false; void off.then((f) => f()); };
  }, [windowLabel, server]);
  return [text, () => setText("")];
}

/** « Sortie » (bottom panel, jet-01): a language server's log, chosen in the header, and « Redémarrer ». */
export function OutputPanel(props: IDockviewPanelProps) {
  const { windowLabel, workspace } = useWorkbench();
  const servers = useServers(windowLabel);
  const chosen = useOutputEntry();
  const keys = projectServers(servers, workspace.root).map(([k]) => k);
  const keysError = useKeybindings().error;
  const entries = [...(servers.configError ? [CONFIG] : []), ...(keysError ? [KEYBINDINGS] : []), ...keys, GIT_OUTPUT, AGENTS_OUTPUT, IDE_OUTPUT];
  const entry = chosen && entries.includes(chosen) ? chosen : entries[0] ?? null;
  const [log, clearLog] = useServerLog(windowLabel, entry);
  const menu = useContextMenu();
  const fail = useFail();
  const text = entry === CONFIG ? servers.configError ?? "" : entry === KEYBINDINGS ? keysError ?? "" : log;
  const state = entry && entry !== CONFIG && entry !== KEYBINDINGS && entry !== GIT_OUTPUT && entry !== AGENTS_OUTPUT && entry !== IDE_OUTPUT ? servers.states.get(entry) : undefined;

  // Several roots of one server: the root's folder tells them apart.
  const name = (k: string) => (k === CONFIG || k === KEYBINDINGS || k === GIT_OUTPUT || k === AGENTS_OUTPUT || k === IDE_OUTPUT ? k : keys.filter((o) => serverId(o) === serverId(k)).length > 1 ? `${serverId(k)} · ${baseName(serverRoot(k))}` : serverId(k));
  const items: MenuEntry[] = entries.map((k) => ({ type: "checkbox-item", key: k, label: name(k), checked: k === entry, onSelect: () => selectOutput(k) }));

  // Follows the end of the log unless the user scrolled up (also after lines arrived while the tab was hidden).
  const body = useRef<HTMLPreElement>(null);
  const atEnd = useRef(true);
  const follow = () => { if (atEnd.current && body.current) body.current.scrollTop = body.current.scrollHeight; };
  useLayoutEffect(follow, [text]);
  useEffect(() => {
    const d = props.api.onDidVisibilityChange((e) => e.isVisible && requestAnimationFrame(follow));
    return () => d.dispose();
  }, [props.api]);

  const onLogMenu = (e: React.MouseEvent) => {
    const sel = window.getSelection();
    const selected = sel && body.current?.contains(sel.anchorNode) ? sel.toString() : "";
    menu.open(e, [
      { type: "item", icon: Copy, key: "sel", label: tr("outputPanel.copy_selection"), disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", icon: Copy, key: "all", label: tr("outputPanel.copy_the_whole_log"), disabled: !text, onSelect: () => void copyText(text, fail) },
      ...(entry === GIT_OUTPUT || entry === AGENTS_OUTPUT ? [{ type: "item", icon: Eraser, key: "clear", label: tr("outputPanel.clear_view"), disabled: !text, onSelect: clearLog } as const] : []),
      ...(state ? [
        { type: "item", icon: Eraser, key: "clear", label: tr("outputPanel.clear_view"), disabled: !text, onSelect: clearLog } as const,
        { type: "separator", key: "s" } as const,
        { type: "item", icon: RotateCw, key: "restart", label: tr("outputPanel.restart_server"), onSelect: () => void core.lspRestart(entry!).catch(fail) } as const,
      ] : []),
    ]);
  };

  return (
    <div className="flex h-full flex-col bg-surface">
      <div className="flex h-9 shrink-0 items-center gap-2 pl-2 pr-2.5">
        {entry ? (
          <DropdownMenu
            className="shrink-0"
            items={items}
            trigger={(open) => (
              <button type="button" aria-label={tr("outputPanel.choose_output")} onClick={open} className="flex h-7 items-center gap-1.5 whitespace-nowrap rounded-md px-2 text-[12.5px] text-text hover:bg-surface-hover">
                {name(entry)}<ChevronDown size={14} strokeWidth={1.75} className="text-text-muted" />
              </button>
            )}
          />
        ) : null}
        {state && <span className={`shrink-0 text-[11.5px] ${state.kind === "failed" ? "text-danger" : "text-text-muted"}`}>{stateLabel(state)}</span>}
        {state && failure(state) && <span title={failure(state)!} className="min-w-0 truncate text-[11.5px] text-text-muted">{failure(state)}</span>}
        <span className="flex-1" />
        {state && <Button size="sm" variant="secondary" onClick={() => void core.lspRestart(entry!)}>{tr("outputPanel.restart")}</Button>}
      </div>
      <pre
        ref={body}
        onContextMenu={onLogMenu}
        onScroll={(e) => { const el = e.currentTarget; if (el.clientHeight) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 4; }}
        className="selectable min-h-0 flex-1 overflow-auto whitespace-pre-wrap break-words px-4 pb-2.5 font-mono text-[12px] leading-[19px] text-text"
      >
        {entry ? text || <span className="text-text-muted">{tr("outputPanel.no_output_yet")}</span> : <span className="text-text-muted">{tr("outputPanel.no_language_server_has_started")}</span>}
      </pre>
      {menu.element}
    </div>
  );
}
