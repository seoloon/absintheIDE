import { useEffect, useState } from "react";
import { Check, FilePlus2 } from "lucide-react";
import { useDialogs } from "@coresys/cscl-ui";
import { core } from "../lib/core";
import { useFail } from "../lib/clipboard";
import { fileType } from "../lib/fileType";
import { baseName } from "../lib/paths";
import { useWorkbench } from "../workbench/context";
import { acceptFiles, rejectFiles, showDiff } from "./actions";
import type { FileSummary } from "./agentsStore";
import { DiffLines, diffLines } from "./ToolBlock";

const button = "inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 text-[12px] font-medium disabled:opacity-50";
const TAG: Partial<Record<FileSummary["status"], string>> = { created: "Nouveau", deleted: "Supprimé", renamed: "Renommé", binary: "Binaire" };

/** The first block of the first text file, as a mini diff (at most 6 lines). */
function useFirstBlock(session: string, files: FileSummary[]) {
  const [lines, setLines] = useState<{ sign: "-" | "+"; text: string }[]>([]);
  const first = files.find((f) => f.status === "modified")?.path;
  const key = JSON.stringify(files);
  useEffect(() => {
    if (!first) return setLines([]);
    let alive = true;
    void core.proposalsFile(session, first).then((f) => {
      const h = f.proposal?.kind === "text" ? f.proposal.hunks[0] : undefined;
      if (alive) setLines(h ? diffLines(h.userText, h.agentText).slice(0, 6) : []);
    }, () => alive && setLines([]));
    return () => { alive = false; };
  }, [session, first, key]);
  return lines;
}

/** « n fichiers modifiés +a −r » (jet-01 Main): what the session proposes, a row per file (« Nouveau »), the first
 * block as a mini diff, « Rejeter » / « Voir le diff » / « Accepter » (every block but conflicts, conception §4.4). A
 * row opens its file's diff. */
export function ChangesCard({ session, files }: { session: string; files: FileSummary[] }) {
  const { windowLabel, dock } = useWorkbench();
  const dialogs = useDialogs();
  const fail = useFail();
  const [busy, setBusy] = useState(false);
  const first = useFirstBlock(session, files);
  const added = files.reduce((n, f) => n + f.added, 0);
  const removed = files.reduce((n, f) => n + f.removed, 0);
  const run = (f: () => Promise<unknown>) => { setBusy(true); void f().catch(fail).finally(() => setBusy(false)); };
  const diff = (path: string) => run(() => showDiff(windowLabel, session, path).then((id) => dock?.getPanel(id)?.api.setActive()));
  return (
    <div className="overflow-hidden rounded-[10px] border border-border bg-surface-raised">
      <div className="flex items-center gap-2 border-b border-border px-2.5 py-2">
        <FilePlus2 size={14} strokeWidth={1.75} className="shrink-0 text-text-muted" />
        <span className="font-medium">{files.length} fichier{files.length > 1 ? "s" : ""} modifié{files.length > 1 ? "s" : ""}</span>
        <span className="flex-1" />
        {added > 0 && <span className="font-mono text-[11.5px] text-accent">+{added}</span>}
        {removed > 0 && <span className="font-mono text-[11.5px] text-danger">−{removed}</span>}
      </div>
      {files.map((f) => {
        const type = fileType(baseName(f.path));
        return (
          <button key={f.path} type="button" title={f.path} onClick={() => diff(f.path)} className="flex h-[var(--absinthe-row)] w-full items-center gap-1.5 whitespace-nowrap pl-2.5 pr-2.5 text-left text-[12.5px] hover:bg-surface-hover">
            <span className="w-3.5 shrink-0 font-mono text-[10px] font-semibold" style={{ color: type?.color }}>{type?.label}</span>
            <span className="min-w-0 truncate">{baseName(f.path)}</span>
            {TAG[f.status] && (
              <span className="inline-flex h-4 items-center rounded-full border border-[color-mix(in_srgb,var(--color-accent)_45%,transparent)] bg-accent-muted px-1.5 text-[9px] font-semibold uppercase tracking-[0.04em] text-accent">{TAG[f.status]}</span>
            )}
            {f.conflicts > 0 && <span className="text-[11px] text-accent-2">{f.conflicts} conflit{f.conflicts > 1 ? "s" : ""}</span>}
            <span className="flex-1" />
            {f.added > 0 && <span className="font-mono text-[11px] text-accent">+{f.added}</span>}
            {f.removed > 0 && <span className="font-mono text-[11px] text-danger">−{f.removed}</span>}
          </button>
        );
      })}
      {first.length > 0 && <div className="border-t border-border bg-surface py-1.5"><DiffLines lines={first} /></div>}
      <div className="flex flex-wrap gap-1.5 border-t border-border px-2.5 py-2">
        <button type="button" disabled={busy} title={`Rejeter les propositions de ${files.length} fichier${files.length > 1 ? "s" : ""} : elles restent dans la copie de session et ne reviennent que si l’agent les modifie encore.`} onClick={() => run(() => rejectFiles(session, files))} className={`${button} text-text-muted hover:bg-surface-hover hover:text-text`}>Rejeter</button>
        <span className="flex-1" />
        <button type="button" disabled={busy} onClick={() => diff(files[0].path)} className={`${button} border border-border bg-surface-raised text-text hover:bg-surface-hover`}>Voir le diff</button>
        <button type="button" disabled={busy} onClick={() => run(() => acceptFiles(dialogs, windowLabel, session, files))} className={`${button} bg-accent text-bg`}>
          <Check size={14} strokeWidth={1.75} />Accepter
        </button>
      </div>
    </div>
  );
}
