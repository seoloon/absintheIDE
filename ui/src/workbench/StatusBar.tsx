import { useEffect, useState, useSyncExternalStore } from "react";
import { Activity, Cpu, Monitor } from "lucide-react";
import { core, type AppMemory } from "../lib/core";
import { Tooltip } from "../lib/Tooltip";
import { editorStatus, subscribeEditorStatus } from "../editor/editorStatus";
import { maxFrameGap, resetFrameGap } from "../lib/frameGap";
import { ServerStatus } from "../lsp/ServerStatus";

const item = "flex h-6 items-center gap-1.5 whitespace-nowrap rounded-[6px] px-2 text-[11.5px] text-text-muted";

/** Status bar (design jet-01): problems and language servers; cursor, indentation, encoding, line ending,
 * language, screen and window, memory. The branch arrives with phase 3. */
export interface WindowStatus { windowIndex: number; windowCount: number; monitorIndex: number | null; monitorCount: number }

/** « 350 Mo », « 3,4 Go ». */
const megabytes = (mb: number) => (mb < 1024 ? `${mb} Mo` : `${(mb / 1024).toFixed(1).replace(".", ",")} Go`);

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
      <ServerStatus />
      {perf && (
        <>
          <Tooltip label="Mode mesure (ABSINTHE_PERF=1) : latence frappe → affichage">
            <span className={item}>
              frappe p50 {ed?.latency ? ed.latency.p50.toFixed(1) : "—"} · p95 {ed?.latency ? ed.latency.p95.toFixed(1) : "—"} ms (n={ed?.latency?.n ?? 0})
            </span>
          </Tooltip>
          <Tooltip label="Plus long gel d’image depuis la remise à zéro. Cliquer pour remettre à zéro.">
            <button type="button" className={`${item} hover:bg-surface-hover hover:text-text`} onClick={() => { resetFrameGap(); setGap(0); }}>
              <Activity size={14} strokeWidth={1.75} /> gel max {Math.round(gap)} ms
            </button>
          </Tooltip>
        </>
      )}
      <div className="flex-1" />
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
          {win.monitorIndex ? `Écran ${win.monitorIndex}` : "Écran"} · fenêtre {win.windowIndex}/{win.windowCount}
        </span>
      )}
      {memory !== null && (
        <Tooltip
          label={
            <>
              <div>{memory.parts.map(([name, mb]) => `${name} ${megabytes(mb)}`).join(" · ")}</div>
              <div className="text-text-muted">Mémoire privée de l’application et des processus qu’elle a lancés</div>
            </>
          }
        >
          <span className={item}>
            <Cpu size={14} strokeWidth={1.75} /> {memory.total} Mo
          </span>
        </Tooltip>
      )}
    </footer>
  );
}
