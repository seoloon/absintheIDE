import { useState } from "react";
import { Button, TextField, useDialogs } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { db } from "./dbStore";
import { respText } from "./RedisBrowser";
import { tr } from "../lib/i18n.ts";

/** A Redis command line: what is typed is sent as it is (`KEYS` is refused, `FLUSHALL` and the like ask first). */
export function RedisConsole({ id, name, onClose }: { id: string; name: string; onClose: () => void }) {
  const dialogs = useDialogs();
  const [line, setLine] = useState("");
  const [log, setLog] = useState<{ cmd: string; out: string; ok: boolean }[]>([]);
  const run = async () => {
    const cmd = line.trim();
    if (!cmd) return;
    setLine("");
    const push = (out: string, ok: boolean) => setLog((l) => [...l, { cmd, out, ok }]);
    try {
      let reply = await db.redisCommand(id, cmd, false);
      if (reply.kind === "confirm") {
        const ok = await dialogs.confirm({ title: tr("redisConsole.run_this_command"), body: <div className="flex flex-col gap-2"><pre className="rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px]">{cmd}</pre><span className="text-danger">{reply.reason}</span></div>, confirmLabel: tr("redisConsole.run"), destructive: true });
        if (ok !== true) return push(tr("redisConsole.cancelled"), false);
        reply = await db.redisCommand(id, cmd, true);
      }
      if (reply.kind === "result") push(respText(reply.resp), reply.resp.kind !== "error");
    } catch (e) {
      push(String(e), false);
    }
  };
  return (
    <AppModal onClose={onClose} labelledBy="redis-console-title">
      <form className="flex h-[60vh] w-[640px] max-w-full flex-col gap-3 p-6" onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <h1 id="redis-console-title" className="text-base font-semibold">{tr("redisConsole.redis_console")}{" "}{name}</h1>
        <div className="selectable min-h-0 flex-1 overflow-auto rounded-md border border-border bg-bg p-2 font-mono text-[12px]">
          {log.length === 0 && <span className="text-text-muted">{tr("redisConsole.type_a_command_for_example")}</span>}
          {log.map((l, i) => <div key={i}><div className="text-accent">&gt; {l.cmd}</div><pre className={`whitespace-pre-wrap break-all ${l.ok ? "text-text" : "text-danger"}`}>{l.out}</pre></div>)}
        </div>
        <div className="flex items-end gap-2"><TextField label={tr("redisConsole.command")} mono className="flex-1" value={line} onChange={(e) => setLine(e.target.value)} autoFocus /><Button type="submit">{tr("redisConsole.send")}</Button></div>
      </form>
    </AppModal>
  );
}
