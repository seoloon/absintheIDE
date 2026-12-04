import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { ChangeSet, EditorState, type Extension } from "@codemirror/state";
import { EditorView, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { MergeView, type Chunk, getChunks, getOriginalDoc, goToNextChunk, goToPreviousChunk, originalDocChangeEffect, unifiedMergeView, type DiffConfig } from "@codemirror/merge";
import { ChevronDown, ChevronUp } from "lucide-react";
import { IconButton, InlineBanner } from "@coresys/cscl-ui";
import { core, onCore, type FileText } from "../lib/core";
import { fileType } from "../lib/fileType";
import { Segmented } from "../lib/Segmented";
import { Tooltip } from "../lib/Tooltip";
import { useFail } from "../lib/clipboard";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMac, matchShortcut } from "../workbench/keymap";
import { cmTheme } from "../editor/cmTheme";
import { coreCollab } from "../editor/collab";
import { registerEditor } from "../editor/commands";
import { languageFor } from "../editor/languages";
import { useRunOp } from "./confirmLoss";
import { diffActions, diffFileName, diffTitle, type BlockAction, type DiffSide } from "./diffSides";
import { chunkLines, discardHunk, lf, stageHunk, toText, unstageHunk } from "./hunks";
import { useGit } from "./gitStore";

/** A side's content: `raw` as git or the disk gives it (its line endings); `doc`/`version`: the core document. */
interface Content extends FileText { raw: string; doc?: number; version?: number }

const LARGE_BYTES = 5 * 1024 * 1024;
const LARGE_LINES = 50_000;
const kio = (c: Content) => (c.exists ? `${Math.max(1, Math.round(c.size / 1024))} Kio` : "absent");
const bytes = (text: string) => Array.from(new TextEncoder().encode(text));
/** Revisions that move (the others are fixed): read again with each status. */
const moving = (s: DiffSide) => s.kind === "rev" && ["HEAD", "INDEX", ":1", ":2", ":3"].includes(s.rev);

async function load(window: string, workspace: number, side: DiffSide): Promise<Content> {
  const of = (t: FileText): Content => ({ ...t, raw: t.text ?? "" });
  switch (side.kind) {
    case "rev": return of(await core.gitFileAt(window, side.rev, side.path));
    case "file": return of(await core.fileTextAt(side.path));
    case "text": return { text: side.text, raw: side.text, binary: false, size: side.text.length, exists: true };
    case "worktree": {
      if (side.doc == null) return of(await core.fileTextAt(side.path));
      const snap = await invoke<{ text: string; version: number }>("open_document", { workspace, doc: side.doc });
      return { text: snap.text, raw: snap.text, binary: false, size: snap.text.length, exists: true, doc: side.doc, version: snap.version };
    }
  }
}

// jet-01 Git (centre): changed lines at 10 %, changed text at 26–28 % with a 3 px radius, spacers at 3 % of the text.
const diffTheme = EditorView.theme({
  "&": { fontSize: "12px" },
  "&.cm-merge-a": { borderRight: "1px solid var(--color-border)" },
  ".cm-content": { paddingTop: "6px" },
  "&.cm-merge-a .cm-changedLine, .cm-deletedChunk": { backgroundColor: "color-mix(in srgb, var(--color-danger) 10%, transparent)" },
  "&.cm-merge-b .cm-changedLine, & .cm-inlineChangedLine": { backgroundColor: "color-mix(in srgb, var(--color-accent) 10%, transparent)" },
  "&.cm-merge-a .cm-changedText, .cm-deletedChunk .cm-deletedText": { background: "color-mix(in srgb, var(--color-danger) 28%, transparent)", borderRadius: "3px" },
  "&.cm-merge-b .cm-changedText": { background: "color-mix(in srgb, var(--color-accent) 26%, transparent)", borderRadius: "3px" },
  ".cm-mergeSpacer": { backgroundColor: "color-mix(in srgb, var(--color-text) 3%, transparent)" },
  ".cm-deletedChunk": { paddingLeft: "0" },
  ".cm-collapsedLines": { color: "var(--color-text-muted)", background: "var(--color-surface-raised)", fontFamily: "var(--font-sans)", fontSize: "11.5px" },
});

/** The one change turning `from` into `to` (common start and end kept): the view keeps its folds and cursor. */
function narrowed(from: string, to: string): { from: number; to: number; insert: string } {
  const next = lf(to);
  let start = 0;
  while (start < from.length && start < next.length && from[start] === next[start]) start++;
  let end = 0;
  while (end < from.length - start && end < next.length - start && from[from.length - 1 - end] === next[next.length - 1 - end]) end++;
  return { from: start, to: from.length - end, insert: next.slice(start, next.length - end) };
}

const PHRASES = EditorState.phrases.of({ "$ unchanged lines": "$ lignes inchangées", "$ more lines": "$ lignes de plus" });

interface Summary { chunks: readonly Chunk[]; current: number; added: number; removed: number }
const NONE: Summary = { chunks: [], current: -1, added: 0, removed: 0 };

/** « Diff » (jet-01 Git, centre; conception §3): two versions of a file side by side (`MergeView`) or unified, the
 * working copy editable and bound to the core document (the same one as editor tabs), the others read-only;
 * blocks staged, unstaged or rejected one at a time. */
export function DiffPanel(props: IDockviewPanelProps<{ info: PanelInfo }>) {
  const { windowLabel, workspace } = useWorkbench();
  const kind = props.params.info.kind;
  const [left, right] = kind.type === "diff" ? [kind.left, kind.right] : [null, null];
  const host = useRef<HTMLDivElement>(null);
  const status = useGit().info?.status;
  const run = useRunOp();
  const fail = useFail();
  const shortcut = useShortcutLabel();
  const [mode, setMode] = useState<"split" | "unified">("split");
  const [contents, setContents] = useState<{ left: Content; right: Content } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [summary, setSummary] = useState<Summary>(NONE);
  const [epoch, setEpoch] = useState(0);
  // The views of the current mode: `a` (left, absent when unified) and `b` (right).
  const views = useRef<{ a: EditorView | null; b: EditorView | null; merge: MergeView | null }>({ a: null, b: null, merge: null });
  const raws = useRef<{ left: string; right: string }>({ left: "", right: "" });
  const lastSide = useRef<"a" | "b">("b");
  // Saves the working-copy side (its local edits reach the core first).
  const saveRef = useRef<(() => Promise<void>) | null>(null);
  const actions = left && right ? diffActions(left, right) : { file: null, block: [] as BlockAction[] };

  // Both sides are read once per mode (a worktree side's snapshot starts its collaboration).
  useEffect(() => {
    if (!left || !right) return;
    let cancelled = false;
    setError(null);
    Promise.all([load(windowLabel, workspace.id, left), load(windowLabel, workspace.id, right)]).then(
      ([l, r]) => { if (!cancelled) { raws.current = { left: l.raw, right: r.raw }; setContents({ left: l, right: r }); } },
      (e) => { if (!cancelled) setError(String(e)); },
    );
    return () => { cancelled = true; };
  }, [windowLabel, workspace.id, JSON.stringify(left), JSON.stringify(right), mode, epoch]);

  const large = contents && [contents.left, contents.right].some((c) => c.size > LARGE_BYTES || c.raw.split("\n").length > LARGE_LINES);
  const binary = contents && (contents.left.binary || contents.right.binary);

  // The views, built once the contents are there.
  useEffect(() => {
    if (!contents || binary || !host.current || !left || !right) return;
    const conf: DiffConfig = large ? { scanLimit: 500, timeout: 2000 } : { scanLimit: 500 };
    let cancelled = false;
    const cleanups: (() => void)[] = [];
    const summarize = () => {
      const { a, b } = views.current;
      if (!b) return;
      const chunks = getChunks(b.state)?.chunks ?? [];
      const side = lastSide.current === "a" && a ? a : b;
      const head = side.state.selection.main.head;
      const isA = side === a;
      const current = chunks.findIndex((c) => (isA ? c.fromA <= head && head <= c.endA : c.fromB <= head && head <= c.endB));
      const original = a ? a.state.doc : getOriginalDoc(b.state);
      let added = 0, removed = 0;
      for (const c of chunks) { added += chunkLines(b.state.doc, c.fromB, c.toB); removed += chunkLines(original, c.fromA, c.toA); }
      setSummary((s) => (s.chunks === chunks && s.current === current ? s : { chunks, current, added, removed }));
    };
    const sideExtensions = (side: DiffSide, c: Content, which: "a" | "b"): Extension[] => {
      const path = side.kind === "text" ? "" : side.path;
      const base: Extension[] = [
        lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), search({ top: true }),
        ...languageFor(path), cmTheme, diffTheme, PHRASES,
        EditorView.updateListener.of((u) => {
          if (u.selectionSet && u.view.hasFocus) lastSide.current = which;
          if (u.docChanged || u.selectionSet || u.transactions.length) summarize();
        }),
      ];
      if (side.kind !== "worktree" || c.doc == null) return [...base, EditorState.readOnly.of(true), keymap.of([...defaultKeymap, ...searchKeymap])];
      const doc = c.doc;
      const sync = coreCollab(workspace.id, doc, c.version ?? 0, () => { if (!cancelled) setEpoch((n) => n + 1); });
      const save = async () => {
        const v = which === "a" ? views.current.a : views.current.b;
        if (v) await sync.flush(v).then(() => invoke("save_document", { workspace: workspace.id, doc })).catch(fail);
      };
      saveRef.current = save;
      // Edits from the other windows and tabs of this document.
      void onCore(windowLabel, (e) => {
        const v = which === "a" ? views.current.a : views.current.b;
        if (e.type === "docChanged" && e.doc === doc && v) sync.pull(v);
      }).then((off) => {
        if (cancelled) return off();
        cleanups.push(off);
        const v = which === "a" ? views.current.a : views.current.b;
        if (v) sync.pull(v);
      });
      return [...base, history(), sync.extension, keymap.of([{ key: "Mod-s", run: () => (void save(), true), preventDefault: true }, indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap])];
    };
    const { left: l, right: r } = contents;
    if (mode === "split") {
      const merge = new MergeView({
        a: { doc: l.raw, extensions: sideExtensions(left, l, "a") },
        b: { doc: r.raw, extensions: sideExtensions(right, r, "b") },
        parent: host.current, gutter: false, diffConfig: conf,
      });
      merge.dom.style.height = "100%";
      views.current = { a: merge.a, b: merge.b, merge };
    } else {
      const b = new EditorView({
        parent: host.current,
        state: EditorState.create({
          doc: r.raw,
          extensions: [sideExtensions(right, r, "b"), unifiedMergeView({ original: toText(l.raw), gutter: false, mergeControls: false, diffConfig: conf })],
        }),
      });
      b.dom.style.height = "100%";
      views.current = { a: null, b, merge: null };
    }
    // Opens on the first block (jet-01: the block bar acts on it).
    const first = getChunks(views.current.b!.state)?.chunks[0];
    if (first) views.current.b!.dispatch({ selection: { anchor: first.fromB }, effects: EditorView.scrollIntoView(first.fromB, { y: "center" }) });
    summarize();
    const unregister = registerEditor(props.api.id, {
      save: () => void saveRef.current?.(),
      find: () => { const v = views.current.b; if (v) { v.focus(); openSearchPanel(v); } },
      lsp: () => {}, slintPreview: () => {}, servers: [],
    });
    return () => {
      cancelled = true;
      unregister();
      cleanups.forEach((f) => f());
      saveRef.current = null;
      views.current.merge?.destroy();
      if (!views.current.merge) views.current.b?.destroy();
      views.current = { a: null, b: null, merge: null };
      setSummary(NONE);
    };
  }, [contents]);

  // HEAD, the index and a conflict's stages move with each status: a read-only side follows (the view stays).
  useEffect(() => {
    if (!left || !right || !contents) return;
    let cancelled = false;
    for (const [which, side] of [["left", left], ["right", right]] as const) {
      if (!moving(side) || side.kind !== "rev") continue;
      void core.gitFileAt(windowLabel, side.rev, side.path).then((t) => {
        const raw = t.text ?? "";
        if (cancelled || t.binary || raw === raws.current[which]) return;
        raws.current[which] = raw;
        const { a, b } = views.current;
        if (which === "right" && b) b.dispatch({ changes: narrowed(b.state.doc.toString(), raw) });
        else if (a) a.dispatch({ changes: narrowed(a.state.doc.toString(), raw) });
        else if (b) {
          const orig = getOriginalDoc(b.state);
          b.dispatch({ effects: originalDocChangeEffect(b.state, ChangeSet.of(narrowed(orig.toString(), raw), orig.length)) });
        }
      }, () => {});
    }
    return () => { cancelled = true; };
  }, [status]);

  const move = useCallback((dir: 1 | -1) => {
    const { a, b } = views.current;
    const v = lastSide.current === "a" && a ? a : b;
    if (!v) return;
    (dir > 0 ? goToNextChunk : goToPreviousChunk)(v);
    v.focus();
  }, []);

  const repoPathOf = (s: DiffSide | null) => (s?.kind === "rev" ? s.path : null);
  const filePath = repoPathOf(left) ?? repoPathOf(right);

  const blockAction = async (action: BlockAction) => {
    const { a, b } = views.current;
    const chunk = summary.chunks[summary.current];
    if (!b || !chunk || !left || !right) return;
    const original = a ? a.state.doc.toString() : getOriginalDoc(b.state).toString();
    if (action === "discard") {
      b.dispatch({ changes: discardHunk(original, b.state.doc, chunk), userEvent: "revert", scrollIntoView: true });
      b.focus();
    } else if (filePath) {
      const content = action === "stage" ? stageHunk(raws.current.left, b.state.doc.toString(), chunk) : unstageHunk(raws.current.left, raws.current.right, chunk);
      await run({ kind: "stageContent", path: filePath, content: bytes(content) });
    }
  };

  const fileAction = async () => {
    if (!filePath || !actions.file) return;
    // The file as git will read it from the disk: what is typed here first.
    if (actions.file === "stage" && saveRef.current) await saveRef.current();
    await run({ kind: actions.file, paths: [filePath] });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const id = matchShortcut(e.nativeEvent, isMac, true);
    if (id !== "nextChange" && id !== "prevChange") return;
    e.preventDefault();
    e.stopPropagation();
    move(id === "nextChange" ? 1 : -1);
  };

  if (!left || !right) return null;
  const name = diffFileName(left, right);
  const type = fileType(name);
  const chunk = summary.chunks[summary.current];
  const blockLabel: Record<BlockAction, string> = { discard: "Rejeter le bloc", stage: "Indexer le bloc", unstage: "Désindexer le bloc" };
  const primary = actions.block.find((x) => x !== "discard");

  return (
    <div className="flex h-full flex-col bg-surface text-[13px]" onKeyDownCapture={onKeyDown}>
      <div className="flex h-11 shrink-0 items-center gap-2.5 border-b border-border pl-4 pr-2">
        {type && <span className="font-mono text-[10px] font-semibold" style={{ color: type.color }}>{type.label}</span>}
        <span className="truncate font-medium">{name}</span>
        <span className="shrink-0 font-mono text-[11.5px] text-text-muted">{diffTitle(left, right)}</span>
        {!binary && <span className="shrink-0 font-mono text-[12px] text-accent">+{summary.added}</span>}
        {!binary && <span className="shrink-0 font-mono text-[12px] text-danger">−{summary.removed}</span>}
        <span className="flex-1" />
        <Segmented ariaLabel="Mode d’affichage" value={mode} onChange={setMode} options={[{ value: "split", label: "Côte à côte" }, { value: "unified", label: "Unifié" }]} />
        <Tooltip label="Bloc précédent" shortcut={shortcut("prevChange")}>
          <IconButton aria-label="Bloc précédent" className="size-7 rounded-md" disabled={!summary.chunks.length} onClick={() => move(-1)}><ChevronUp strokeWidth={1.75} /></IconButton>
        </Tooltip>
        <Tooltip label="Bloc suivant" shortcut={shortcut("nextChange")}>
          <IconButton aria-label="Bloc suivant" className="size-7 rounded-md" disabled={!summary.chunks.length} onClick={() => move(1)}><ChevronDown strokeWidth={1.75} /></IconButton>
        </Tooltip>
        {actions.file && (
          <button type="button" onClick={() => void fileAction()} className="flex h-7 items-center rounded-md border border-border bg-surface-raised px-2.5 text-[12px] font-medium whitespace-nowrap hover:bg-surface-hover">
            {actions.file === "stage" ? "Indexer le fichier" : "Retirer de l’index"}
          </button>
        )}
      </div>
      {large && <InlineBanner variant="warning" className="m-2" message="Fichier volumineux (plus de 5 Mio ou 50 000 lignes) : la comparaison est approximative." />}
      {error && <p className="px-4 py-2 text-[12px] text-danger">{error}</p>}
      {binary && contents ? (
        <p className="flex flex-1 items-center justify-center text-[12.5px] text-text-muted">Fichier binaire : {kio(contents.left)} → {kio(contents.right)}</p>
      ) : (
        <div ref={host} className="selectable min-h-0 flex-1 overflow-hidden" />
      )}
      {actions.block.length > 0 && !binary && (
        <div className="flex shrink-0 items-center gap-2 border-t border-border px-3 py-2 text-[12px] text-text-muted">
          <span>{summary.chunks.length === 0 ? "Aucune différence" : chunk ? `Bloc ${summary.current + 1} sur ${summary.chunks.length}` : `${summary.chunks.length} bloc${summary.chunks.length > 1 ? "s" : ""} : placez le curseur dans l’un d’eux`}</span>
          <span className="flex-1" />
          {actions.block.includes("discard") && (
            <button type="button" disabled={!chunk} onClick={() => void blockAction("discard")} className="flex h-7 items-center rounded-md px-2.5 font-medium text-text-muted hover:bg-surface-hover hover:text-text disabled:opacity-50">
              {blockLabel.discard}
            </button>
          )}
          {primary && (
            <button type="button" disabled={!chunk} onClick={() => void blockAction(primary)} className="flex h-7 items-center rounded-md border border-border bg-surface-raised px-2.5 font-medium text-text hover:bg-surface-hover disabled:opacity-50">
              {blockLabel[primary]}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
