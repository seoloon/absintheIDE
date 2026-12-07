import { useEffect, useState } from "react";
import { ChevronRight, Copy } from "lucide-react";
import { useContextMenu } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { copyText, useFail } from "../lib/clipboard";
import { useDebug } from "./session";
import { tr } from "../lib/i18n.ts";

/** DAP `Variable` (a scope is one too, without a value). */
interface Variable { name: string; value: string; type?: string; variablesReference: number; evaluateName?: string }
interface Scope { name: string; variablesReference: number; expensive?: boolean }

type OpenMenu = (e: React.MouseEvent, v: Variable) => void;

/** One row; its children are read from the adapter when it is opened. */
function Row({ session, v, depth, open: initially, scope, menu }: { session: number; v: Variable; depth: number; open: boolean; scope: boolean; menu: OpenMenu }) {
  const [open, setOpen] = useState(initially);
  const [children, setChildren] = useState<Variable[] | null>(null);
  const ref = v.variablesReference;
  useEffect(() => {
    if (!open || !ref || children) return;
    core.debugRequest<{ variables: Variable[] }>(session, "variables", { variablesReference: ref }).then(
      (r) => setChildren(r.variables),
      (e) => setChildren([{ name: "", value: String(e), variablesReference: 0 }]),
    );
  }, [open, ref, children, session]);
  return (
    <>
      <button
        type="button"
        role="treeitem"
        aria-expanded={ref ? open : undefined}
        aria-level={depth + 1}
        onClick={() => ref && setOpen(!open)}
        onContextMenu={(e) => { if (!scope) menu(e, v); }}
        title={v.type ? `${v.name} : ${v.type}` : undefined}
        style={{ paddingLeft: 8 + depth * 14 }}
        className="flex h-[var(--absinthe-row)] w-full items-center gap-1 whitespace-nowrap rounded-[6px] pr-2 text-left text-[12.5px] hover:bg-surface-hover"
      >
        <ChevronRight size={14} strokeWidth={1.75} className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""} ${ref ? "" : "invisible"}`} />
        {scope ? (
          <span className="font-medium">{v.name}</span>
        ) : (
          <>
            <span className="shrink-0 font-mono text-[12px] text-[var(--absinthe-syntax-keyword)]">{v.name}</span>
            {v.name && <span className="shrink-0 text-text-muted">:</span>}
            <span className="min-w-0 truncate font-mono text-[12px]">{v.value}</span>
          </>
        )}
      </button>
      {open && children?.map((c, i) => <Row key={`${c.name}:${i}`} session={session} v={c} depth={depth + 1} open={false} scope={false} menu={menu} />)}
      {open && ref > 0 && !children && <div style={{ paddingLeft: 30 + depth * 14 }} className="h-[var(--absinthe-row)] text-[12.5px] leading-[var(--absinthe-row)] text-text-muted">{tr("variablesPanel.loading")}</div>}
    </>
  );
}

/** « Variables »: the chosen frame's scopes (Locals open), each value opened on demand. Right-click: copy the value
 * or the expression that reads it. */
export function VariablesPanel() {
  const d = useDebug();
  const menu = useContextMenu();
  const fail = useFail();
  const [scopes, setScopes] = useState<Scope[] | null>(null);
  const session = d.active;
  const frame = d.frame?.id;
  useEffect(() => {
    setScopes(null);
    if (session == null || frame == null) return;
    let alive = true;
    core.debugRequest<{ scopes: Scope[] }>(session, "scopes", { frameId: frame }).then((r) => alive && setScopes(r.scopes), () => alive && setScopes([]));
    return () => { alive = false; };
  }, [session, frame]);

  const onMenu: OpenMenu = (e, v) => menu.open(e, [
    { type: "item", icon: Copy, key: "value", label: tr("variablesPanel.copy_value"), onSelect: () => void copyText(v.value, fail) },
    { type: "item", icon: Copy, key: "expr", label: tr("variablesPanel.copy_expression"), onSelect: () => void copyText(v.evaluateName ?? v.name, fail) },
  ]);

  return (
    <div role="tree" aria-label="Variables" className="min-h-0 flex-1 overflow-auto px-2 pb-2">
      {session == null || frame == null ? (
        <p className="px-2 py-1 text-[12.5px] text-text-muted">{tr("variablesPanel.variables_show_when_the_program")}</p>
      ) : (
        scopes?.map((s, i) => (
          <Row key={`${frame}:${s.name}`} session={session} v={{ name: s.name, value: "", variablesReference: s.variablesReference }} depth={0} open={i === 0 && !s.expensive} scope menu={onMenu} />
        ))
      )}
      {menu.element}
    </div>
  );
}
