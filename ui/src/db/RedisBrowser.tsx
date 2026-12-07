import { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight, KeyRound, RefreshCw } from "lucide-react";
import { IconButton, useDialogs } from "@coresys/cscl-ui";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import { db } from "./dbStore";
import type { RedisValue, Resp } from "./dbModel";
import { tr } from "../lib/i18n.ts";

interface Folder { name: string; path: string; folders: Map<string, Folder>; keys: string[] }

/** Keys grouped by « : » into a tree (`user:1:name` → user › 1 › user:1:name). Pure. */
export function groupKeys(keys: string[]): Folder {
  const root: Folder = { name: "", path: "", folders: new Map(), keys: [] };
  for (const key of [...keys].sort()) {
    const parts = key.split(":");
    let at = root;
    for (const p of parts.slice(0, -1)) {
      let next = at.folders.get(p);
      if (!next) at.folders.set(p, (next = { name: p, path: `${at.path}${p}:`, folders: new Map(), keys: [] }));
      at = next;
    }
    at.keys.push(key);
  }
  return root;
}

const respText = (r: Resp): string => (r.kind === "nil" ? "(nil)" : r.kind === "int" ? String(r.value) : r.kind === "text" ? r.text : r.kind === "error" ? r.message : r.items.map(respText).join("\n"));

function FolderView({ f, depth, open, toggle, pick, selected }: { f: Folder; depth: number; open: Set<string>; toggle: (p: string) => void; pick: (k: string) => void; selected: string | null }) {
  return (
    <>
      {[...f.folders.values()].map((c) => (
        <div key={c.path}>
          <button type="button" onClick={() => toggle(c.path)} style={{ paddingLeft: 8 + depth * 14 }} className="flex h-[26px] w-full items-center gap-1.5 pr-2 text-left text-[12.5px] text-text hover:bg-surface-hover">
            {open.has(c.path) ? <ChevronDown size={13} strokeWidth={1.75} /> : <ChevronRight size={13} strokeWidth={1.75} />}{c.name}
          </button>
          {open.has(c.path) && <FolderView f={c} depth={depth + 1} open={open} toggle={toggle} pick={pick} selected={selected} />}
        </div>
      ))}
      {f.keys.map((k) => (
        <button key={k} type="button" onClick={() => pick(k)} style={{ paddingLeft: 22 + depth * 14 }} className={`flex h-[26px] w-full items-center gap-1.5 pr-2 text-left font-mono text-[12px] ${selected === k ? "bg-accent-muted" : "hover:bg-surface-hover"}`}>
          <KeyRound size={12} strokeWidth={1.75} className="shrink-0 text-text-muted" /><span className="truncate">{k.split(":").pop()}</span>
        </button>
      ))}
    </>
  );
}

/** A Redis connection's keys: `SCAN` pages (never `KEYS`), grouped by « : », the selected key's value by its type. */
export function RedisBrowser({ id }: { id: string }) {
  const fail = useFail();
  const dialogs = useDialogs();
  const [keys, setKeys] = useState<string[]>([]);
  const [cursor, setCursor] = useState<number | null>(0);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [value, setValue] = useState<RedisValue | null>(null);
  const load = (from: number, reset: boolean) => db.redisScan(id, "*", from, 200).then(([next, found]) => { setKeys((k) => (reset ? found : [...new Set([...k, ...found])])); setCursor(next === 0 ? null : next); }, fail);
  useEffect(() => { void load(0, true); }, [id]); // eslint-disable-line react-hooks/exhaustive-deps
  const tree = useMemo(() => groupKeys(keys), [keys]);
  const pick = (k: string) => void db.redisValue(id, k).then(setValue, fail);
  const view = value && (
    <div className="selectable mx-2.5 mb-2 rounded-md border border-border bg-bg p-2 text-[12px]">
      <div className="mb-1 flex justify-between text-text-muted"><span className="truncate font-mono">{value.key}</span><span>{value.data.type} · {value.size}{value.truncated ? " (1 000 premiers)" : ""}{value.ttlMs != null ? ` · TTL ${Math.round(value.ttlMs / 1000)} s` : ""}</span></div>
      <pre className="max-h-60 overflow-auto whitespace-pre-wrap break-all font-mono text-[11.5px] text-text">{JSON.stringify(Object.fromEntries(Object.entries(value.data).filter(([k]) => k !== "type")), null, 1)}</pre>
    </div>
  );
  return (
    <div className="pb-1">
      <div className="flex items-center justify-between px-3 text-[11px] text-text-muted"><span>{keys.length}{" "}{tr("redisBrowser.keys")}{cursor !== null ? tr("redisBrowser.scanning") : ""}</span>
        <Tooltip label={tr("redisBrowser.reload_keys")} side="top"><IconButton aria-label={tr("redisBrowser.reload_keys")} size="sm" variant="ghost" onClick={() => { setValue(null); void load(0, true); }}><RefreshCw size={13} strokeWidth={1.75} /></IconButton></Tooltip></div>
      <FolderView f={tree} depth={0} open={open} toggle={(p) => setOpen((s) => { const n = new Set(s); if (n.has(p)) n.delete(p); else n.add(p); return n; })} pick={pick} selected={value?.key ?? null} />
      {cursor !== null && <button type="button" className="px-3 py-1 text-[12px] text-accent hover:underline" onClick={() => void load(cursor, false)}>{tr("redisBrowser.load_more")}</button>}
      {view}
      <button type="button" className="px-3 py-1 text-[12px] text-text-muted hover:text-text" onClick={() => void dialogs.confirm({ title: tr("redisBrowser.redis_console"), body: tr("redisBrowser.open_the_connection_menu_redis"), confirmLabel: tr("redisBrowser.close"), destructive: false })} hidden>·</button>
    </div>
  );
}

export { respText };
