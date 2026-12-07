import { Fragment, useEffect, useState, useSyncExternalStore } from "react";
import { Activity, ArrowDown, ArrowUp, Cpu, GitBranch, Monitor, Shield, ShieldAlert, ShieldCheck } from "lucide-react";
import { DropdownMenu } from "@coresys/cscl-ui";
import { core, type AppMemory } from "../lib/core";
import { Tooltip } from "../lib/Tooltip";
import { editorStatus, subscribeEditorStatus } from "../editor/editorStatus";
import { maxFrameGap, resetFrameGap } from "../lib/frameGap";
import { ServerStatus } from "../lsp/ServerStatus";
import { TaskStatus } from "../project/TaskStatus";
import { BranchPicker } from "../git/BranchPicker";
import { useRunOp } from "../git/confirmLoss";
import { useGit } from "../git/gitStore";
import { settings } from "../lib/settings";
import { dismissTrust, useRestricted } from "../project/projectStore";
import { useTrustActions } from "./TrustBanner";
import { UpdateStatus } from "./UpdateStatus";
import { AgentsStatus } from "../agents/AgentsStatus";
import { EnvironmentPicker } from "./EnvironmentPicker";
import { SshStatusItem } from "../ssh/SshStatusItem";
import { tr, language } from "../lib/i18n.ts";

const item = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted";

/** Status bar (design jet-01): Git branch (its menu) and `↑n ↓m` (Pull / Push), problems and language servers; cursor,
 * the running tasks (« tauri dev · :1420 »); cursor, indentation, encoding, line ending, language, screen and window, memory. */
export interface WindowStatus { windowIndex: number; windowCount: number; monitorIndex: number | null; monitorCount: number }

/** « 350 Mo », « 3,4 Go ». */
const megabytes = (mb: number) => (mb < 1024 ? tr("statusBar.mb", { mb }) : `${new Intl.NumberFormat(language, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(mb / 1024)} Go`);

export function StatusBar({ win }: { win: WindowStatus | null }) {
  const ed = useSyncExternalStore(subscribeEditorStatus, editorStatus);
  const [memory, setMemory] = useState<AppMemory | null>(null);
  const [perf, setPerf] = useState(false);
  const [gap, setGap] = useState(0);

  useEffect(() => {
    let alive = true;
    const tick = () => void core.appMemory().then((m) => alive && setMemory(m), () => {});
    tick();
    const t = setInterval(tick, 3000);
    void core.perfMode().then((p) => alive && setPerf(p));
    return () => { alive = false; clearInterval(t); };
  }, []);

  useEffect(() => {
    if (!perf) return;
    const t = setInterval(() => setGap(maxFrameGap()), 500);
    return () => clearInterval(t);
  }, [perf]);

  return (
    <footer className="mx-3 flex h-8 shrink-0 items-center gap-1 overflow-hidden">
      <TrustBadge />
      <GitStatusItems />
      <ServerStatus />
      <TaskStatus />
      <AgentsStatus />
      <SshStatusItem />
      <EnvironmentPicker />
      {perf && (
        <>
          <Tooltip label={tr("statusBar.measure_mode_absinthe_perf_1")}>
            <span className={item}>
              {tr("statusBar.keystroke_p50")}{" "}{ed?.latency ? ed.latency.p50.toFixed(1) : "—"} · p95 {ed?.latency ? ed.latency.p95.toFixed(1) : "—"} ms (n={ed?.latency?.n ?? 0})
            </span>
          </Tooltip>
          <Tooltip label={tr("statusBar.longest_frame_freeze_since_the")}>
            <button type="button" className={`${item} hover:bg-surface-hover hover:text-text`} onClick={() => { resetFrameGap(); setGap(0); }}>
              <Activity size={14} strokeWidth={1.75} />{" "}{tr("statusBar.max_freeze")}{" "}{Math.round(gap)} ms
            </button>
          </Tooltip>
        </>
      )}
      <div className="flex-1" />
      <UpdateStatus />
      {ed && (
        <>
          <span className={item}>Ln {ed.line}, Col {ed.col}</span>
          <span className={`${item} max-[900px]:hidden`}>{ed.indent}</span>
          <span className={`${item} max-[900px]:hidden`}>UTF-8</span>
          <span className={`${item} max-[900px]:hidden`}>{ed.lineEnding}</span>
          <span className={item}>{ed.language}</span>
        </>
      )}
      {win && (
        <span className={`${item} max-[1100px]:hidden`}>
          <Monitor size={14} strokeWidth={1.75} />
          {win.monitorIndex ? tr("statusBar.screen", { monitorIndex: win.monitorIndex }) : tr("statusBar.screen_2")}{" "}{tr("statusBar.window")}{" "}{win.windowIndex}/{win.windowCount}
        </span>
      )}
      {memory !== null && (
        <Tooltip
          label={
            <>
              <div className="grid grid-cols-[auto_auto] gap-x-4">
                {memory.parts.map(([name, mb]) => (
                  <Fragment key={name}>
                    <span>{name}</span>
                    <span className="text-right tabular-nums">{megabytes(mb)}</span>
                  </Fragment>
                ))}
              </div>
              <div className="mt-1 text-text-muted">{tr("statusBar.private_memory_of_the_application")}</div>
            </>
          }
        >
          <span className={item}>
            <Cpu size={14} strokeWidth={1.75} /> {memory.total}{" "}{tr("statusBar.mb_2")}
          </span>
        </Tooltip>
      )}
    </footer>
  );
}

/** « Mode restreint » (conception phase 3 §12): the banner's choice, from the status bar. */
function TrustBadge() {
  const restricted = useRestricted();
  const a = useTrustActions();
  if (!restricted) return null;
  return (
    <DropdownMenu
      align="start"
      items={[
        { type: "item", icon: ShieldCheck, key: "trust", label: tr("statusBar.trust"), onSelect: a.trust },
        ...(a.trustParent ? [{ type: "item", icon: ShieldCheck, key: "parent", label: tr("statusBar.trust_the_parent_folder", { parent: a.parent }), onSelect: a.trustParent } as const] : []),
        { type: "item", icon: Shield, key: "stay", label: tr("statusBar.stay_in_restricted_mode"), onSelect: dismissTrust },
      ]}
      trigger={(open) => (
        <Tooltip label={tr("statusBar.the_project_s_code_is")}>
          <button type="button" className={`${item.replace("text-text-muted", "text-accent-2")} hover:bg-surface-hover`} onClick={open}>
            <ShieldAlert size={14} strokeWidth={1.75} />{tr("statusBar.restricted_mode")}
          </button>
        </Tooltip>
      )}
    />
  );
}

/** The branch (click: the branch menu) and how far it is from its upstream (click: Pull / Push), as in jet-01. */
function GitStatusItems() {
  const { info, running } = useGit();
  const status = info?.status;
  const run = useRunOp();
  if (!status) return null;
  const button = `${item} hover:bg-surface-hover hover:text-text`;
  return (
    <>
      <BranchPicker align="start" trigger={(open) => (
        <Tooltip label={tr("statusBar.branch_switch_create_merge")}>
          <button type="button" className={button} onClick={open}>
            <GitBranch size={14} strokeWidth={1.75} />{status.branch ?? tr("statusBar.detached_head", { value: status.oid?.slice(0, 7) ?? "?" })}
          </button>
        </Tooltip>
      )} />
      {status.upstream && (
        <DropdownMenu
          align="start"
          items={[
            { type: "item", icon: ArrowDown, key: "pull", label: tr("statusBar.pull_to_fetch", { behind: status.behind }), disabled: running > 0, onSelect: () => void run({ kind: "pull", remote: null, strategy: null }) },
            { type: "item", icon: ArrowUp, key: "push", label: tr("statusBar.push_to_send", { ahead: status.ahead }), disabled: running > 0, onSelect: () => void run({ kind: "push", remote: null, setUpstream: false, forceWithLease: settings().gitForceWithLease }) },
          ]}
          trigger={(open) => (
            <Tooltip label={tr("statusBar.commit_s_to_push_to", { ahead: status.ahead, behind: status.behind, upstream: status.upstream })}>
              <button type="button" className={button} onClick={open} aria-label={tr("statusBar.ahead_behind", { ahead: status.ahead, behind: status.behind })}>
                <ArrowUp size={14} strokeWidth={1.75} />{status.ahead}<ArrowDown size={14} strokeWidth={1.75} />{status.behind}
              </button>
            </Tooltip>
          )}
        />
      )}
    </>
  );
}
