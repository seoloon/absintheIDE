import type { ReactNode } from "react";
import { tr } from "../lib/i18n.ts";

export interface Pending { text: string; reason: string; production: boolean; connection: string }

/** The body of the box that asks before a statement runs: each statement in a fixed font, why it needs a confirmation,
 * the connection and, when it is one, the « production » mark. No key accepts it by default. */
export function confirmBody(list: Pending[]): ReactNode {
  return (
    <div className="flex flex-col gap-2">
      {list.map((s, i) => (
        <div key={i} className="flex flex-col gap-1">
          <pre className="selectable max-h-[30vh] overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-surface-raised px-3 py-2 font-mono text-[12px] text-text">{s.text}</pre>
          <span className="text-[12px] text-danger">{s.reason}</span>
        </div>
      ))}
      <span className="text-text-muted">
        {tr("confirmStatement.connection_named", { name: list[0]?.connection })}{list.some((s) => s.production) && <b className="ml-2 rounded-full border border-danger/50 px-2 py-0.5 text-[10px] uppercase text-danger">production</b>}
      </span>
    </div>
  );
}
