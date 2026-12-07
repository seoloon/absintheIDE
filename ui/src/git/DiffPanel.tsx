import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { IDockviewPanelProps } from "dockview-react";
import { ChangeSet, EditorState, RangeSet, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, GutterMarker, drawSelection, gutterLineClass, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers, type DecorationSet } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, selectAll } from "@codemirror/commands";
import { openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { MergeView, type Chunk, getChunks, getOriginalDoc, goToNextChunk, goToPreviousChunk, originalDocChangeEffect, unifiedMergeView } from "@codemirror/merge";
import { ChevronDown, ChevronUp, ClipboardPaste, Copy, FileTextIcon, Minus, Plus, Scissors, Search, TextSelect, Undo2 } from "lucide-react";
import { IconButton, InlineBanner, useContextMenu, type MenuEntry } from "@coresys/cscl-ui";
import { core, onCore, type FileText, type ProposalFile } from "../lib/core";
import { fileType } from "../lib/fileType";
import { Segmented } from "../lib/Segmented";
import { Tooltip } from "../lib/Tooltip";
import { copyText, editorClipboard, pasteText, useFail } from "../lib/clipboard";
import { editorShortcuts } from "../workbench/editorKeys";
import type { PanelInfo } from "../dock/types";
import { useWorkbench } from "../workbench/context";
import { useShortcutLabel } from "../workbench/shortcuts";
import { isMac, matchShortcut } from "../workbench/keymap";
import { cmTheme } from "../editor/cmTheme";
import { coreCollab } from "../editor/collab";
import { registerEditor } from "../editor/commands";
import { languageFor } from "../editor/languages";
import { useRunOp } from "./confirmLoss";
import { diffActions, diffFileName, diffTitle, editable, type BlockAction, type DiffSide } from "./diffSides";
import { repoAbsolute } from "./compare";
import { DIFF_CONFIG, chunkLines, discardHunk, lf, stageHunk, toText, unstageHunk } from "./hunks";
import { useGit } from "./gitStore";
import { acceptHunk, acceptIds, hunkAt, rejectHunk } from "../agents/reviewActions";
import { idsOf } from "../agents/agentsStore";
import { useDialogs } from "@coresys/cscl-ui";
import { tr, trn } from "../lib/i18n.ts";

/** A side's content: `raw` as git or the disk gives it (its line endings); `doc`/`version`: the core document. */
interface Content extends FileText { raw: string; doc?: number; version?: number; proposal?: ProposalFile }

const LARGE_BYTES = 5 * 1024 * 1024;
const LARGE_LINES = 50_000;
const kio = (c: Content) => (c.exists ? tr("diffPanel.kib", { value: Math.max(1, Math.round(c.size / 1024)) }) : "absent");
const bytes = (text: string) => Array.from(new TextEncoder().encode(text));
/** Revisions that move (the others are fixed): read again with each status. */
const moving = (s: DiffSide) => s.kind === "rev" && ["HEAD", "INDEX", ":1", ":2", ":3"].includes(s.rev);

async function load(window: string, workspace: number, side: DiffSide): Promise<Content> {
  const of = (t: FileText): Content => ({ ...t, raw: t.text ?? "" });
  switch (side.kind) {
    case "rev": return of(await core.gitFileAt(window, side.rev, side.path));
    case "file": return of(await core.fileTextAt(window, side.path));
    case "agent": {
      const f = await core.proposalsFile(side.session, side.path);
      const text = (side.part === "agent" ? f.agent : f.user) ?? "";
      return { text, raw: text, binary: false, size: text.length, exists: true, proposal: f };
    }
    case "text": return { text: side.text, raw: side.text, binary: false, size: side.text.length, exists: true };
    case "worktree": {
      if (side.doc == null) return of(await core.fileTextAt(window, side.path));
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
  // The tint covers the line numbers too; lines that only exist on one side are tinted, their text not highlighted.
  ".cm-gutterElement.cm-tint-a": { backgroundColor: "color-mix(in srgb, var(--color-danger) 10%, transparent)" },
  ".cm-gutterElement.cm-tint-b": { backgroundColor: "color-mix(in srgb, var(--color-accent) 10%, transparent)" },
  ".cm-onlyOneSide .cm-changedText": { background: "none" },
});

class Tint extends GutterMarker {
  constructor(cls: string) { super(); this.elementClass = cls; }
}
const TINTS = { a: new Tint("cm-tint-a"), b: new Tint("cm-tint-b") };
const ONE_SIDE = Decoration.line({ class: "cm-onlyOneSide" });

/** The changed lines of side `which`, for the line numbers' tint and the lines only that side has. */
function changeMarks(which: "a" | "b"): Extension {
  type Marks = { chunks: readonly Chunk[] | null; gutter: RangeSet<GutterMarker>; lines: DecorationSet };
  const build = (state: EditorState, prev?: Marks): Marks => {
    const chunks = getChunks(state)?.chunks ?? null;
    if (prev && chunks === prev.chunks) return prev;
    const gutter = [], lines = [];
    for (const c of chunks ?? []) {
      const [from, to, alone] = which === "a" ? [c.fromA, c.toA, c.fromB === c.toB] : [c.fromB, c.toB, c.fromA === c.toA];
      for (let pos = from; from !== to && pos <= Math.min(to - 1, state.doc.length);) {
        const line = state.doc.lineAt(pos);
        gutter.push(TINTS[which].range(line.from));
        if (alone) lines.push(ONE_SIDE.range(line.from));
        pos = line.to + 1;
      }
    }
    return { chunks, gutter: RangeSet.of(gutter), lines: Decoration.set(lines) };
  };
  return StateField.define<Marks>({
    create: (state) => build(state),
    update: (v, tr) => build(tr.state, v),
    provide: (f) => [gutterLineClass.from(f, (v) => v.gutter), EditorView.decorations.from(f, (v) => v.lines)],
  });
}

/** The one change turning `from` into `to` (common start and end kept): the view keeps its folds and cursor. */
function narrowed(from: string, to: string): { from: number; to: number; insert: string } {
  const next = lf(to);
  let start = 0;
  while (start < from.length && start < next.length && from[start] === next[start]) start++;
  let end = 0;
  while (end < from.length - start && end < next.length - start && from[from.length - 1 - end] === next[next.length - 1 - end]) end++;
  return { from: start, to: from.length - end, insert: next.slice(start, next.length - end) };
}

const PHRASES = EditorState.phrases.of({ "$ unchanged lines": tr("diffPanel.unchanged_lines"), "$ more lines": tr("diffPanel.more_lines") });

/** The blocks, and the one under the cursor of the side last used (`-1`: none). */
function atCursor(a: EditorView | null, b: EditorView, last: "a" | "b"): { chunks: readonly Chunk[]; current: number } {
  const chunks = getChunks(b.state)?.chunks ?? [];
  const isA = last === "a" && !!a;
  const head = (isA ? a! : b).state.selection.main.head;
  return { chunks, current: chunks.findIndex((c) => (isA ? c.fromA <= head && head <= c.endA : c.fromB <= head && head <= c.endB)) };
}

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
  const dialogs = useDialogs();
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
  const saveRef = useRef<(() => Promise<boolean>) | null>(null);
  const actions = left && right ? diffActions(left, right) : { file: null, block: [] as BlockAction[] };
  const { openFile } = useWorkbench();
  const root = useGit().info?.root ?? null;
  const menu = useContextMenu();
  // The sides, compared by value (a clipboard side is serialised once per change, not per render).
  const sidesKey = useMemo(() => JSON.stringify([left, right]), [kind]);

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
  }, [windowLabel, workspace.id, sidesKey, mode, epoch]);

  const large = useMemo(() => !!contents && [contents.left, contents.right].some((c) => c.size > LARGE_BYTES || c.raw.split("\n").length > LARGE_LINES), [contents]);
  const binary = contents && (contents.left.binary || contents.right.binary);

  // The views, built once the contents are there.
  useEffect(() => {
    if (!contents || binary || !host.current || !left || !right) return;
    const conf = DIFF_CONFIG;
    let cancelled = false;
    const cleanups: (() => void)[] = [];
    const summarize = () => {
      const { a, b } = views.current;
      if (!b) return;
      const { chunks, current } = atCursor(a, b, lastSide.current);
      const original = a ? a.state.doc : getOriginalDoc(b.state);
      let added = 0, removed = 0;
      for (const c of chunks) { added += chunkLines(b.state.doc, c.fromB, c.toB); removed += chunkLines(original, c.fromA, c.toA); }
      setSummary((s) => (s.chunks === chunks && s.current === current ? s : { chunks, current, added, removed }));
    };
    const sideExtensions = (side: DiffSide, c: Content, which: "a" | "b"): Extension[] => {
      const path = side.kind === "text" ? "" : side.path;
      const base: Extension[] = [
        lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), search({ top: true }),
        ...languageFor(path), cmTheme, diffTheme, PHRASES, changeMarks(which),
        EditorView.updateListener.of((u) => {
          if (u.selectionSet && u.view.hasFocus) lastSide.current = which;
          if (u.docChanged || u.selectionSet || u.transactions.length) summarize();
        }),
      ];
      const clip = editorClipboard(fail);
      // Find, select all and the clipboard from the bindings in use (« Réglages › Raccourcis »).
      const keys = { find: (v: EditorView) => openSearchPanel(v), selectAll, copy: clip.copy };
      if (!editable(side) || c.doc == null) return [...base, EditorState.readOnly.of(true), editorShortcuts(keys), keymap.of([...defaultKeymap, ...searchKeymap])];
      const doc = c.doc;
      const sync = coreCollab(workspace.id, doc, c.version ?? 0, () => { if (!cancelled) setEpoch((n) => n + 1); });
      // `false` when it could not be saved (the error is shown).
      const save = async () => {
        const v = which === "a" ? views.current.a : views.current.b;
        if (!v) return false;
        return sync.flush(v).then(() => invoke("save_document", { workspace: workspace.id, doc })).then(() => true, (e) => { void fail(e); return false; });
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
      return [
        ...base, history(), sync.extension, editorShortcuts({ ...keys, save: () => void save(), cut: clip.cut, paste: clip.paste }),
        keymap.of([indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap]),
      ];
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
  // The index's path (a staged rename: HEAD's side has the old one).
  const filePath = repoPathOf(right) ?? repoPathOf(left);

  // The review of a session's proposal: the diff's blocks are the core's (`proposals_file`), accepted or rejected here.
  const review = right?.kind === "agent" ? right : null;
  const reviewBlock = () => {
    const { a, b } = views.current;
    const chunk = currentChunk();
    const hunks = contents?.right.proposal?.proposal;
    if (!a && !b) return null;
    if (!chunk || hunks?.kind !== "text") return null;
    const doc = a ? a.state.doc : getOriginalDoc(b!.state);
    const start = doc.lineAt(chunk.fromA).number - 1;
    const end = chunk.toA > chunk.fromA ? doc.lineAt(chunk.toA - 1).number : start;
    return hunkAt(hunks.hunks, start, end) ?? null;
  };
  const reviewAct = async (what: "accept" | "reject", whole = false) => {
    if (!review) return;
    const f = contents?.right.proposal;
    const done = async () => { setEpoch((n) => n + 1); };
    try {
      if (whole && f) {
        const ids = idsOf(f, what === "reject");
        if (!ids.length) return;
        if (what === "accept") {
          const ok = await acceptIds(dialogs, windowLabel, review.session, review.path, ids);
          if (!ok) return;
        } else {
          await core.proposalsReject(review.session, ids);
          const { b } = views.current;
          if (b && contents) b.dispatch({ changes: { from: 0, to: b.state.doc.length, insert: contents.left.raw } });
          return;
        }
      } else {
        const h = reviewBlock();
        if (!h) return;
        if (what === "accept") { if (!(await acceptHunk(dialogs, windowLabel, review.session, review.path, h))) return; }
        else {
          await rejectHunk(review.session, h);
          // Rejected: the block leaves the view (the right side takes the user's text back; nothing is written).
          const { a, b } = views.current;
          const chunk = currentChunk();
          if (b && chunk) {
            b.dispatch({ changes: discardHunk(a ? a.state.doc.toString() : getOriginalDoc(b.state).toString(), b.state.doc, chunk) });
            goToNextChunk(b);
          }
          return;
        }
      }
      await done();
    } catch (e) { void fail(e); }
  };

  /** The block under the cursor (read from the views: a right-click has just moved it). */
  const currentChunk = () => {
    const { a, b } = views.current;
    if (!b) return null;
    const { chunks, current } = atCursor(a, b, lastSide.current);
    return chunks[current] ?? null;
  };

  const blockAction = async (action: BlockAction) => {
    const { a, b } = views.current;
    const chunk = currentChunk();
    if (!b || !chunk || !left || !right) return;
    const original = a ? a.state.doc.toString() : getOriginalDoc(b.state).toString();
    if (action === "discard") {
      b.dispatch({ changes: discardHunk(original, b.state.doc, chunk), userEvent: "revert", scrollIntoView: true });
      b.focus();
    } else if (filePath) {
      // The index as this diff read it: staged meanwhile elsewhere (a terminal), it would be overwritten.
      const index = action === "stage" ? raws.current.left : raws.current.right;
      const now = await core.gitFileAt(windowLabel, "INDEX", filePath).catch(() => null);
      if (!now || (now.text ?? "") !== index) {
        setEpoch((n) => n + 1);
        return void fail(tr("diffPanel.this_file_s_index_changed"));
      }
      const content = action === "stage" ? stageHunk(index, b.state.doc.toString(), chunk) : unstageHunk(raws.current.left, index, chunk);
      await run({ kind: "stageContent", path: filePath, content: bytes(content) });
    }
  };

  const fileAction = async () => {
    if (!filePath || !actions.file) return;
    // The file as git will read it from the disk: what is typed here first (not staged if that fails).
    if (actions.file === "stage" && saveRef.current && !(await saveRef.current())) return;
    await run({ kind: actions.file, paths: [filePath] });
  };

  // Right-click (cscl-ui menu, keys shown): editing, blocks, the file, the display.
  const onContextMenu = (e: React.MouseEvent) => {
    const { a, b } = views.current;
    const target = (e.target as Element).closest(".cm-editor");
    const v = a && target === a.dom ? a : b && target === b.dom ? b : null;
    if (v) {
      lastSide.current = v === a ? "a" : "b";
      const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
      const sel = v.state.selection.main;
      if (pos != null && (pos < sel.from || pos > sel.to)) v.dispatch({ selection: { anchor: pos } });
    }
    const canEdit = !!v && !v.state.readOnly;
    const selected = v ? v.state.selection.ranges.filter((r) => !r.empty).map((r) => v.state.sliceDoc(r.from, r.to)).join(v.state.lineBreak) : "";
    const replace = (text: string, userEvent: string) => { if (v) { v.focus(); v.dispatch({ ...v.state.replaceSelection(text), userEvent, scrollIntoView: true }); } };
    const chunk = currentChunk();
    const side = v === a ? left : right;
    const abs = side?.kind === "worktree" ? side.path : side?.kind === "rev" && root ? repoAbsolute(side.path, root) : null;
    const blockLabel: Record<BlockAction, string> = { discard: tr("diffPanel.discard_hunk"), stage: tr("diffPanel.stage_hunk"), unstage: tr("diffPanel.unstage_hunk") };
    menu.open(e, [
      { type: "item", icon: Scissors, key: "cut", label: tr("diffPanel.cut"), shortcut: shortcut("cut"), disabled: !canEdit || !selected, onSelect: () => void copyText(selected, fail).then((ok) => ok && replace("", "delete.cut")) },
      { type: "item", icon: Copy, key: "copy", label: tr("diffPanel.copy"), shortcut: shortcut("copy"), disabled: !selected, onSelect: () => void copyText(selected, fail) },
      { type: "item", icon: ClipboardPaste, key: "paste", label: tr("diffPanel.paste"), shortcut: shortcut("paste"), disabled: !canEdit, onSelect: () => void pasteText((t) => replace(t, "input.paste"), fail) },
      { type: "item", icon: TextSelect, key: "all", label: tr("diffPanel.select_all"), shortcut: shortcut("selectAll"), disabled: !v, onSelect: () => { if (v) { v.focus(); selectAll(v); } } },
      { type: "item", icon: Search, key: "find", label: tr("diffPanel.find"), shortcut: shortcut("find"), disabled: !v, onSelect: () => { if (v) { v.focus(); openSearchPanel(v); } } },
      { type: "separator", key: "s-blocks" },
      { type: "item", icon: ChevronUp, key: "prev", label: tr("diffPanel.previous_hunk"), shortcut: shortcut("prevChange"), disabled: !summary.chunks.length, onSelect: () => move(-1) },
      { type: "item", icon: ChevronDown, key: "next", label: tr("diffPanel.next_hunk"), shortcut: shortcut("nextChange"), disabled: !summary.chunks.length, onSelect: () => move(1) },
      ...(review ? [
        { type: "item", icon: Plus, key: "r-accept", label: tr("diffPanel.accept_hunk"), shortcut: `Alt+${tr("keys.shift")}+A`, disabled: !chunk, onSelect: () => void reviewAct("accept") } as MenuEntry,
        { type: "item", icon: Undo2, key: "r-reject", label: tr("diffPanel.reject_hunk"), shortcut: `Alt+${tr("keys.shift")}+R`, danger: true, disabled: !chunk, onSelect: () => void reviewAct("reject") } as MenuEntry,
      ] : []),
      ...actions.block.map((x): MenuEntry => ({ type: "item", icon: { discard: Undo2, stage: Plus, unstage: Minus }[x], key: x, label: blockLabel[x], danger: x === "discard", disabled: !chunk, onSelect: () => void blockAction(x) })),
      ...(actions.file ? [{ type: "item", icon: actions.file === "stage" ? Plus : Minus, key: "file", label: actions.file === "stage" ? tr("diffPanel.stage_file") : tr("diffPanel.unstage"), onSelect: () => void fileAction() } as MenuEntry] : []),
      { type: "separator", key: "s-file" },
      { type: "item", icon: FileTextIcon, key: "open", label: tr("diffPanel.open_file"), disabled: !abs, onSelect: () => abs && openFile(abs) },
      { type: "separator", key: "s-mode" },
      { type: "checkbox-item", key: "split", label: tr("diffPanel.side_by_side"), checked: mode === "split", onSelect: () => setMode("split") },
      { type: "checkbox-item", key: "unified", label: tr("diffPanel.unified"), checked: mode === "unified", onSelect: () => setMode("unified") },
    ]);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (review && e.altKey && e.shiftKey && (e.code === "KeyA" || e.code === "KeyR")) {
      e.preventDefault();
      e.stopPropagation();
      return void reviewAct(e.code === "KeyA" ? "accept" : "reject");
    }
    const id = matchShortcut(e.nativeEvent, isMac, "editor");
    if (id !== "nextChange" && id !== "prevChange") return;
    e.preventDefault();
    e.stopPropagation();
    move(id === "nextChange" ? 1 : -1);
  };

  if (!left || !right) return null;
  const name = diffFileName(left, right);
  const type = fileType(name);
  const chunk = summary.chunks[summary.current];
  const blockLabel: Record<BlockAction, string> = { discard: tr("diffPanel.discard_hunk"), stage: tr("diffPanel.stage_hunk"), unstage: tr("diffPanel.unstage_hunk") };
  const primary = actions.block.find((x) => x !== "discard");

  return (
    <div className="@container flex h-full flex-col bg-surface text-[13px]" onKeyDownCapture={onKeyDown}>
      {/* Narrow, the header folds as the title bar does: the revisions, then the mode switch (still in the context
          menu) go; the name shortens; the arrows and the file's button always stay whole. */}
      <div className="flex h-11 shrink-0 items-center gap-2.5 border-b border-border pl-4 pr-2">
        {type && <span className="font-mono text-[10px] font-semibold" style={{ color: type.color }}>{type.label}</span>}
        <span className="min-w-[3ch] shrink-[0.05] truncate font-medium" title={name}>{name}</span>
        <span className="min-w-0 shrink-[8] truncate font-mono text-[11.5px] text-text-muted @max-[560px]:hidden" title={diffTitle(left, right)}>{diffTitle(left, right)}</span>
        {!binary && <span className="shrink-0 font-mono text-[12px] text-accent @max-[420px]:hidden">+{summary.added}</span>}
        {!binary && <span className="shrink-0 font-mono text-[12px] text-danger @max-[420px]:hidden">−{summary.removed}</span>}
        <span className="flex-1" />
        <div className="shrink-0 @max-[500px]:hidden">
          <Segmented ariaLabel={tr("diffPanel.view_mode")} value={mode} onChange={setMode} options={[{ value: "split", label: tr("diffPanel.side_by_side") }, { value: "unified", label: tr("diffPanel.unified") }]} />
        </div>
        <Tooltip label={tr("diffPanel.previous_hunk")} shortcut={shortcut("prevChange")}>
          <IconButton aria-label={tr("diffPanel.previous_hunk")} className="size-7 rounded-md" disabled={!summary.chunks.length} onClick={() => move(-1)}><ChevronUp strokeWidth={1.75} /></IconButton>
        </Tooltip>
        <Tooltip label={tr("diffPanel.next_hunk")} shortcut={shortcut("nextChange")}>
          <IconButton aria-label={tr("diffPanel.next_hunk")} className="size-7 rounded-md" disabled={!summary.chunks.length} onClick={() => move(1)}><ChevronDown strokeWidth={1.75} /></IconButton>
        </Tooltip>
        {review && (
          <>
            <button type="button" onClick={() => void reviewAct("reject", true)} className="flex h-7 shrink-0 items-center rounded-md px-2.5 text-[12px] font-medium whitespace-nowrap text-text-muted hover:bg-surface-hover hover:text-text">{tr("diffPanel.reject_all")}</button>
            <button type="button" onClick={() => void reviewAct("accept", true)} className="flex h-7 shrink-0 items-center rounded-md bg-accent px-2.5 text-[12px] font-medium whitespace-nowrap text-bg">{tr("diffPanel.accept_all")}</button>
          </>
        )}
        {actions.file && (
          <button type="button" onClick={() => void fileAction()} className="flex h-7 shrink-0 items-center rounded-md border border-border bg-surface-raised px-2.5 text-[12px] font-medium whitespace-nowrap hover:bg-surface-hover">
            {actions.file === "stage" ? tr("diffPanel.stage_file") : tr("diffPanel.unstage")}
          </button>
        )}
      </div>
      {large && <InlineBanner variant="warning" className="m-2" message={tr("diffPanel.large_file_over_5_mib")} />}
      {error && <p className="px-4 py-2 text-[12px] text-danger">{error}</p>}
      {binary && contents ? (
        <p className="flex flex-1 items-center justify-center text-[12.5px] text-text-muted">{tr("diffPanel.binary_file")}{" "}{kio(contents.left)} → {kio(contents.right)}</p>
      ) : (
        <div ref={host} className="selectable min-h-0 flex-1 overflow-hidden" onContextMenu={onContextMenu} />
      )}
      {review && !binary && (
        <div className="flex shrink-0 items-center gap-2 border-t border-border px-3 py-2 text-[12px] text-text-muted">
          <span>{summary.chunks.length === 0 ? tr("diffPanel.nothing_left_to_review") : chunk ? tr("diffPanel.hunk_of", { value: summary.current + 1, length: summary.chunks.length, value2: reviewBlock()?.conflict ? tr("diffPanel.conflict_mark") : "" }) : trn("count.block", summary.chunks.length)}</span>
          <span className="flex-1" />
          <Tooltip label={tr("diffPanel.discard_hunk")} shortcut={`Alt+${tr("keys.shift")}+R`}>
            <button type="button" disabled={!chunk} onClick={() => void reviewAct("reject")} className="flex h-7 items-center rounded-md px-2.5 font-medium text-text-muted hover:bg-surface-hover hover:text-text disabled:opacity-50">
              {reviewBlock()?.conflict ? tr("diffPanel.keep_mine") : tr("diffPanel.reject_hunk")}
            </button>
          </Tooltip>
          <Tooltip label={tr("diffPanel.accept_hunk")} shortcut={`Alt+${tr("keys.shift")}+A`}>
            <button type="button" disabled={!chunk} onClick={() => void reviewAct("accept")} className="flex h-7 items-center rounded-md border border-border bg-surface-raised px-2.5 font-medium text-text hover:bg-surface-hover disabled:opacity-50">
              {reviewBlock()?.conflict ? tr("diffPanel.take_the_agent_s") : tr("diffPanel.accept_hunk")}
            </button>
          </Tooltip>
        </div>
      )}
      {actions.block.length > 0 && !binary && (
        <div className="flex shrink-0 items-center gap-2 border-t border-border px-3 py-2 text-[12px] text-text-muted">
          <span>{summary.chunks.length === 0 ? tr("diffPanel.no_difference") : chunk ? tr("diffPanel.hunk_of_2", { value: summary.current + 1, length: summary.chunks.length }) : trn("diffPanel.blocks_pick", summary.chunks.length)}</span>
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
      {menu.element}
    </div>
  );
}
