import { useEffect, useState } from "react";
import { Copy, CornerDownLeft } from "lucide-react";
import { IconButton, TextField } from "@coresys/cscl-ui";
import { AppModal } from "../lib/AppModal";
import { Tooltip } from "../lib/Tooltip";
import { copyText, useFail } from "../lib/clipboard";
import { db, type HistoryEntry } from "./dbStore";

/** « Historique »: what ran on this connection (secrets masked by the core), newest first, searchable; a line goes back
 * into the console or to the clipboard. */
export function HistoryDialog({ connection, name, onInsert, onClose }: { connection: string; name: string; onInsert: (sql: string) => void; onClose: () => void }) {
  const fail = useFail();
  const [filter, setFilter] = useState("");
  const [list, setList] = useState<HistoryEntry[] | null>(null);
  useEffect(() => { void db.history(connection, filter).then(setList, (e) => { setList([]); fail(e); }); }, [connection, filter]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <AppModal onClose={onClose} labelledBy="db-history-title">
      <div className="flex h-[70vh] w-[680px] max-w-full flex-col gap-3 p-6">
        <h1 id="db-history-title" className="text-base font-semibold">Historique · {name}</h1>
        <TextField label="Rechercher" value={filter} onChange={(e) => setFilter(e.target.value)} autoFocus />
        <div className="min-h-0 flex-1 overflow-auto rounded-md border border-border">
          {list?.length === 0 && <p className="p-3 text-[12px] text-text-muted">Aucune instruction.</p>}
          {list?.map((h, i) => (
            <div key={i} className="flex items-start gap-2 border-b border-border/50 px-3 py-2">
              <div className="min-w-0 flex-1">
                <pre className="selectable max-h-24 overflow-hidden whitespace-pre-wrap break-all font-mono text-[12px] text-text">{h.stmt}</pre>
                <div className="text-[11px] text-text-muted">{new Date(h.at * 1000).toLocaleString("fr-FR")} · {h.status}{h.rows != null ? ` · ${h.rows} lignes` : ""} · {h.durationMs} ms</div>
              </div>
              <Tooltip label="Remettre dans la console" side="top"><IconButton aria-label="Remettre dans la console" size="sm" variant="ghost" onClick={() => { onInsert(h.stmt); onClose(); }}><CornerDownLeft size={14} strokeWidth={1.75} /></IconButton></Tooltip>
              <Tooltip label="Copier" side="top"><IconButton aria-label="Copier" size="sm" variant="ghost" onClick={() => void copyText(h.stmt, fail)}><Copy size={14} strokeWidth={1.75} /></IconButton></Tooltip>
            </div>
          ))}
        </div>
      </div>
    </AppModal>
  );
}
