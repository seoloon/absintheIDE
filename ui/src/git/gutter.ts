import { Chunk, type DiffConfig } from "@codemirror/merge";
import { RangeSet, StateEffect, StateField, type EditorState, type Extension, type Text } from "@codemirror/state";
import { EditorView, GutterMarker, gutter } from "@codemirror/view";

/** The index's version of the file (`null`: untracked, or outside a repository: no marks). */
export const setGitBase = StateEffect.define<Text | null>();

// Bounded (conception §3): a quick, imprecise diff past these limits, none at all for a huge file.
const CONF: DiffConfig = { scanLimit: 500, timeout: 50 };
const MAX_LENGTH = 5 * 1024 * 1024;
export const GUTTER_MAX = MAX_LENGTH;

class Mark extends GutterMarker {
  readonly kind: "add" | "mod" | "del";
  constructor(kind: "add" | "mod" | "del") { super(); this.kind = kind; this.elementClass = `cm-git-${kind}`; }
  override eq(other: GutterMarker) { return other instanceof Mark && other.kind === this.kind; }
}
const MARKS = { add: new Mark("add"), mod: new Mark("mod"), del: new Mark("del") };

interface Base { original: Text | null; chunks: readonly Chunk[]; marks: RangeSet<GutterMarker> }

function marksOf(doc: Text, chunks: readonly Chunk[]): RangeSet<GutterMarker> {
  const ranges = [];
  for (const c of chunks) {
    if (c.fromB === c.toB) {
      // Lines deleted: a mark where they were.
      ranges.push(MARKS.del.range(doc.lineAt(Math.min(c.fromB, doc.length)).from));
      continue;
    }
    const kind = c.fromA === c.toA ? MARKS.add : MARKS.mod;
    for (let pos = c.fromB; pos <= Math.min(c.endB, doc.length);) {
      const line = doc.lineAt(pos);
      ranges.push(kind.range(line.from));
      pos = line.to + 1;
    }
  }
  return RangeSet.of(ranges, true);
}

function based(original: Text | null, doc: Text, chunks?: readonly Chunk[]): Base {
  if (!original || doc.length > MAX_LENGTH) return { original, chunks: [], marks: RangeSet.empty };
  const c = chunks ?? Chunk.build(original, doc, CONF);
  return { original, chunks: c, marks: marksOf(doc, c) };
}

const baseField = StateField.define<Base>({
  create: () => ({ original: null, chunks: [], marks: RangeSet.empty }),
  update(v, tr) {
    for (const e of tr.effects) if (e.is(setGitBase)) return based(e.value, tr.state.doc);
    if (!tr.docChanged || !v.original || tr.state.doc.length > MAX_LENGTH) return v;
    return based(v.original, tr.state.doc, Chunk.updateB(v.chunks, v.original, tr.state.doc, tr.changes, CONF));
  },
});

/** The index's text and the block at `pos` (a line of the editor), for the block's actions. */
export function gitBlockAt(state: EditorState, pos: number): { original: Text; chunk: Chunk } | null {
  const { original, chunks } = state.field(baseField);
  const line = state.doc.lineAt(pos);
  const chunk = chunks.find((c) => (c.fromB === c.toB ? state.doc.lineAt(Math.min(c.fromB, state.doc.length)).from === line.from : c.fromB <= line.to && line.from <= c.endB));
  return original && chunk ? { original, chunk } : null;
}

/** Changes of the working copy against the index in the editor's margin (as JetBrains): added, modified, deleted.
 * A click on a mark: `onClick` with the block (its mini-diff: Rejeter, Indexer, Ouvrir le diff). */
export function gitGutter(onClick: (view: EditorView, pos: number, event: MouseEvent) => void): Extension {
  return [
    baseField,
    gutter({
      class: "cm-git-gutter",
      markers: (view) => view.state.field(baseField).marks,
      lineMarkerChange: (u) => u.startState.field(baseField) !== u.state.field(baseField),
      domEventHandlers: {
        mousedown: (view, line, event) => {
          if (!gitBlockAt(view.state, line.from)) return false;
          onClick(view, line.from, event as MouseEvent);
          return true;
        },
      },
    }),
    EditorView.baseTheme({
      ".cm-git-gutter .cm-gutterElement": { width: "5px", cursor: "default" },
      ".cm-git-gutter .cm-git-add, .cm-git-gutter .cm-git-mod, .cm-git-gutter .cm-git-del": { cursor: "pointer" },
      ".cm-git-add": { boxShadow: "inset 3px 0 var(--color-accent)" },
      ".cm-git-mod": { boxShadow: "inset 3px 0 var(--color-accent-2)" },
      ".cm-git-del": { position: "relative" },
      ".cm-git-del::before": {
        content: '""', position: "absolute", left: "0", top: "-4px",
        borderLeft: "5px solid var(--color-danger)", borderTop: "4px solid transparent", borderBottom: "4px solid transparent",
      },
    }),
  ];
}
