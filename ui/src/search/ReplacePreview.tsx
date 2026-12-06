import { useEffect, useState } from "react";
import { AppModal } from "../lib/AppModal";
import { Copy, FileText, LoaderCircle } from "lucide-react";
import { Button, useContextMenu, useDialogs, type MenuEntry } from "@coresys/cscl-ui";
import { invoke } from "@tauri-apps/api/core";
import { flushAll } from "../editor/collab";
import { copyText, useFail } from "../lib/clipboard";
import { relativePath, uriToPath } from "../lib/paths";
import { applyLocally, type EditOutcome } from "../lsp/applyEdit";
import { openUris } from "../lsp/workspace";
import { useWorkbench } from "../workbench/context";
import { currentQuery, runSearch, snippetStart, useSearch, type FileMatches } from "./searchStore";

/** `absinthe_search::TextEdit`: UTF-16 columns of one line. */
interface TextEdit { line: number; start: number; end: number; newText: string }
interface Plan { files: { path: string; edits: TextEdit[] }[]; skipped: string[] }
type Choice = { path: string; selected: [number, number][] };

const key = (path: string, e: { line: number; start: number }) => `${path}\n${e.line}\n${e.start}`;

/** « Remplacer tout » / « Remplacer dans ce fichier »: each match as it is now and as it will be (computed by the core,
 * groups `$1` expanded), a box per match and per file; « Remplacer » applies the chosen ones in one edit (or none), the
 * editors of this window taking theirs as an undoable change. */
export function ReplacePreview({ files, onClose }: { files: FileMatches[]; onClose: () => void }) {
  const { windowLabel, workspace, openFile } = useWorkbench();
  const dialogs = useDialogs();
  const menu = useContextMenu();
  const fail = useFail();
  // Each list's menu (the file behind the preview opens in this window; the preview stays).
  const onMenu = (e: React.MouseEvent, path: string, line?: string) => {
    e.preventDefault();
    e.stopPropagation();
    const items: MenuEntry[] = [
      { type: "item", icon: FileText, key: "open", label: "Ouvrir", onSelect: () => openFile(path) },
      { type: "item", icon: Copy, key: "path", label: "Copier le chemin", onSelect: () => void copyText(path, fail) },
    ];
    if (line !== undefined) items.push({ type: "item", icon: Copy, key: "line", label: "Copier la ligne", onSelect: () => void copyText(line, fail) });
    menu.open(e, items);
  };
  const s = useSearch();
  // What the preview shows is what gets replaced, even if the fields change behind it.
  const [{ query, replacement }] = useState(() => ({ query: currentQuery(), replacement: s.replace }));
  const [plan, setPlan] = useState<Plan | null>(null);
  const [off, setOff] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const texts = new Map(files.map((f) => [f.path, new Map(f.matches.map((m) => [m.line, m.text]))]));
  const rel = (path: string) => relativePath(path, workspace.root).replace(/\\/g, "/");

  useEffect(() => {
    const all: Choice[] = files.map((f) => ({ path: f.path, selected: f.matches.flatMap((m) => m.ranges.map(([start]) => [m.line, start] as [number, number])) }));
    invoke<Plan>("search_preview", { window: windowLabel, query, files: all, replacement }).then(setPlan, (e) => setError(String(e)));
  }, [files, query, replacement, windowLabel]);

  const chosen: Choice[] = (plan?.files ?? [])
    .map((f) => ({ path: f.path, selected: f.edits.filter((e) => !off.has(key(f.path, e))).map((e) => [e.line, e.start] as [number, number]) }))
    .filter((f) => f.selected.length > 0);
  const count = chosen.reduce((n, f) => n + f.selected.length, 0);
  const flip = (keys: string[], on: boolean) => setOff((x) => { const y = new Set(x); for (const k of keys) if (on) y.delete(k); else y.add(k); return y; });

  const apply = async () => {
    setBusy(true);
    setError(null);
    try {
      // Keystrokes not yet pushed: the core checks the matches on the text the editors show.
      await flushAll();
      const r = await invoke<EditOutcome & { skipped: string[] }>("search_replace", { window: windowLabel, query, files: chosen, replacement, local: openUris() });
      const missed: string[] = [];
      for (const l of r.local) if (!(await applyLocally(l).catch(() => false))) missed.push(uriToPath(l.uri));
      onClose();
      void runSearch();
      const problems = [
        ...r.skipped.map((p) => `changé depuis la recherche, non modifié : ${rel(p)}`),
        ...r.unsaved.map((u) => `non enregistré, laissé ouvert : ${u}`),
        ...missed.map((p) => `changé entre-temps, non modifié : ${rel(p)}`),
      ];
      if (problems.length) {
        void dialogs.confirm({
          title: "Remplacement appliqué en partie",
          body: <ul className="selectable list-disc pl-4 text-[12.5px]">{problems.map((p) => <li key={p}>{p}</li>)}</ul>,
          confirmLabel: "Fermer",
          destructive: false,
        });
      }
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <AppModal onClose={() => !busy && onClose()} labelledBy="replace-preview-title" className="max-w-[760px]">
      <div className="flex max-h-[80vh] w-full flex-col gap-3 p-2">
        <h1 id="replace-preview-title" className="text-base font-semibold">Remplacer dans {files.length > 1 ? `${files.length} fichiers` : rel(files[0]?.path ?? "")}</h1>
        <p className="text-[12.5px] text-text-muted">
          « <span className="font-mono text-text">{query.pattern}</span> » par {replacement ? <>« <span className="font-mono text-text">{replacement}</span> »</> : "rien (suppression)"}.
          Les fichiers fermés sont enregistrés ; les documents ouverts sont modifiés comme une frappe (Ctrl+Z dans cette fenêtre).
        </p>
        <div className="min-h-0 flex-1 overflow-auto rounded-lg border border-border bg-surface p-1.5">
          {!plan && !error && <p className="flex items-center gap-2 px-2 py-1 text-[12px] text-text-muted"><LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />Préparation de l’aperçu…</p>}
          {plan?.skipped.map((p) => <p key={p} className="px-2 py-1 text-[12px] text-accent-2">Changé depuis la recherche, laissé de côté : {rel(p)}</p>)}
          {plan?.files.map((f) => {
            const keys = f.edits.map((e) => key(f.path, e));
            const on = keys.filter((k) => !off.has(k)).length;
            return (
              <div key={f.path} className="mb-1.5">
                <label onContextMenu={(ev) => onMenu(ev, f.path)} className="flex h-[var(--absinthe-row)] items-center gap-2 rounded-[6px] px-2 text-[12.5px] font-medium hover:bg-surface-hover">
                  <input type="checkbox" className="accent-[var(--color-accent)]" checked={on === keys.length} ref={(el) => { if (el) el.indeterminate = on > 0 && on < keys.length; }} onChange={(e) => flip(keys, e.target.checked)} />
                  <span className="min-w-0 truncate">{rel(f.path)}</span>
                  <span className="flex h-4 shrink-0 items-center rounded-full border border-border px-1.5 text-[10px] font-semibold text-text-muted">{on}/{keys.length}</span>
                </label>
                {f.edits.map((e) => {
                  const text = texts.get(f.path)?.get(e.line) ?? "";
                  const from = snippetStart(text, e.start);
                  const k = key(f.path, e);
                  return (
                    <label key={k} onContextMenu={(ev) => onMenu(ev, f.path, text)} className="flex h-[var(--absinthe-row)] items-center gap-2 whitespace-nowrap rounded-[6px] pl-6 pr-2 font-mono text-[12px] hover:bg-surface-hover">
                      <input type="checkbox" className="shrink-0 accent-[var(--color-accent)]" checked={!off.has(k)} onChange={(ev) => flip([k], ev.target.checked)} />
                      <span className="w-8 shrink-0 text-right text-[11px] text-text-muted">{e.line + 1}</span>
                      <span className="min-w-0 truncate">
                        {from > 0 && "…"}{text.slice(from, e.start)}
                        <del className="rounded-[3px] bg-danger-muted text-danger">{text.slice(e.start, e.end)}</del>
                        <ins className="rounded-[3px] bg-accent-muted text-accent no-underline">{e.newText}</ins>
                        {text.slice(e.end)}
                      </span>
                    </label>
                  );
                })}
              </div>
            );
          })}
        </div>
        {error && <p className="selectable whitespace-pre-wrap break-words text-[12px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>Annuler</Button>
          <Button type="button" disabled={busy || count === 0} onClick={() => void apply()}>
            {busy && <LoaderCircle size={14} strokeWidth={1.75} className="animate-spin" />}
            Remplacer {count} occurrence{count > 1 ? "s" : ""}{chosen.length > 1 ? ` dans ${chosen.length} fichiers` : ""}
          </Button>
        </div>
      </div>
      {menu.element}
    </AppModal>
  );
}
