import { StateField, type EditorState, type Extension, type Transaction } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view";
import { tr } from "../lib/i18n.ts";

/** Conflict markers in a file (conception §2.6): `<<<<<<<`, `|||||||` (diff3 / zdiff3 base), `=======`, `>>>>>>>`.
 * Positions are offsets in the text; a section runs from the line after its marker to the start of the next marker
 * (its last line break included). */
export interface Range { from: number; to: number }
export interface Conflict {
  /** From the `<<<<<<<` line to the end of the `>>>>>>>` line (its line break included). */
  from: number; to: number;
  ours: Range; base: Range | null; theirs: Range;
  oursLabel: string; theirsLabel: string;
  /** Start of each marker line: `<<<<<<<`, `|||||||` (or -1), `=======`, `>>>>>>>`. */
  markers: [number, number, number, number];
}

interface Open { size: number; from: number; oursFrom: number; oursTo: number; baseFrom: number; baseTo: number; theirsFrom: number; sep: number; baseMark: number; label: string }

/** `<<<<<<< label` of at least 7 characters: its size and label. */
function marker(line: string, ch: string): { size: number; label: string } | null {
  let n = 0;
  while (line[n] === ch) n++;
  if (n < 7 || (n < line.length && line[n] !== " ")) return null;
  return { size: n, label: line.slice(n + 1).trim() };
}

/** Every complete conflict, nested ones included (git lengthens the markers of a conflict inside another), sorted by
 * position. An unclosed or stray marker is not a conflict. */
export function findConflicts(text: string): Conflict[] {
  if (!text.includes("<<<<<<<")) return [];
  const found: Conflict[] = [];
  const stack: Open[] = [];
  let at = 0;
  while (at < text.length) {
    const nl = text.indexOf("\n", at);
    const end = nl < 0 ? text.length : nl + 1;
    const line = text.slice(at, nl < 0 ? text.length : nl).replace(/\r$/, "");
    const top = stack[stack.length - 1];
    const open = line[0] === "<" ? marker(line, "<") : null;
    if (open) {
      stack.push({ size: open.size, from: at, oursFrom: end, oursTo: -1, baseFrom: -1, baseTo: -1, theirsFrom: -1, sep: -1, baseMark: -1, label: open.label });
    } else if (top) {
      const base = line[0] === "|" ? marker(line, "|") : null;
      const close = line[0] === ">" ? marker(line, ">") : null;
      if (base && base.size === top.size && top.sep < 0 && top.baseFrom < 0) {
        top.oursTo = at; top.baseFrom = end; top.baseMark = at;
      } else if (line.trimEnd() === "=".repeat(top.size) && top.sep < 0) {
        if (top.baseFrom >= 0) top.baseTo = at; else top.oursTo = at;
        top.theirsFrom = end; top.sep = at;
      } else if (close && close.size === top.size && top.sep >= 0) {
        stack.pop();
        found.push({
          from: top.from, to: end,
          ours: { from: top.oursFrom, to: top.oursTo },
          base: top.baseFrom >= 0 ? { from: top.baseFrom, to: top.baseTo } : null,
          theirs: { from: top.theirsFrom, to: at },
          oursLabel: top.label, theirsLabel: close.label,
          markers: [top.from, top.baseMark, top.sep, at],
        });
      }
    }
    at = end;
  }
  return found.sort((a, b) => a.from - b.from);
}

/** « Garder la nôtre / la leur / les deux »: the change that replaces the whole conflict (applied as a local
 * transaction: Ctrl+Z undoes it). */
export function resolveConflict(text: string, c: Conflict, keep: "ours" | "theirs" | "both"): { from: number; to: number; insert: string } {
  const ours = text.slice(c.ours.from, c.ours.to);
  const theirs = text.slice(c.theirs.from, c.theirs.to);
  return { from: c.from, to: c.to, insert: keep === "ours" ? ours : keep === "theirs" ? theirs : ours + theirs };
}

// ---- In the editor: decorations and « Garder la nôtre / la leur / les deux » ----

class Keep extends WidgetType {
  readonly at: number;
  constructor(at: number) { super(); this.at = at; }
  override eq(other: Keep) { return other.at === this.at; }
  toDOM(view: EditorView) {
    const bar = document.createElement("div");
    bar.className = "cm-conflict-actions";
    for (const [keep, label] of [["ours", tr("conflicts.keep_ours")], ["theirs", tr("conflicts.keep_theirs")], ["both", tr("conflicts.keep_both")]] as const) {
      const b = bar.appendChild(document.createElement("button"));
      b.type = "button";
      b.textContent = label;
      b.onmousedown = (e) => e.preventDefault();
      b.onclick = () => {
        const text = view.state.doc.toString();
        const c = findConflicts(text).find((x) => x.from === this.at);
        if (c) view.dispatch({ changes: resolveConflict(text, c, keep), userEvent: "input.resolve", scrollIntoView: true });
      };
    }
    return bar;
  }
  override ignoreEvent() { return true; }
}

const lineDeco = (cls: string) => Decoration.line({ class: cls });
const MARKER = lineDeco("cm-conflict-marker"), OURS = lineDeco("cm-conflict-ours"), THEIRS = lineDeco("cm-conflict-theirs"), BASE = lineDeco("cm-conflict-base");

function decorate(state: EditorState): { conflicts: Conflict[]; decorations: DecorationSet } {
  const text = state.doc.toString();
  const conflicts = findConflicts(text);
  if (!conflicts.length) return { conflicts, decorations: Decoration.none };
  const ranges = [];
  const lines = (r: Range, deco: Decoration) => {
    for (let pos = r.from; pos < r.to;) {
      const line = state.doc.lineAt(pos);
      ranges.push(deco.range(line.from));
      pos = line.to + 1;
    }
  };
  for (const c of conflicts) {
    ranges.push(Decoration.widget({ widget: new Keep(c.from), block: true, side: -1 }).range(c.from));
    for (const m of c.markers) if (m >= 0) ranges.push(MARKER.range(m));
    lines(c.ours, OURS);
    if (c.base) lines(c.base, BASE);
    lines(c.theirs, THEIRS);
  }
  return { conflicts, decorations: Decoration.set(ranges, true) };
}

// Every editor has this field: no scan past this size, and none while typing far from a marker.
const MAX_SCAN = 5 * 1024 * 1024;
const NONE = { conflicts: [] as Conflict[], decorations: Decoration.none };

/** Whether a changed line (in the new document) starts like a marker. */
function touchesMarker(tr: Transaction): boolean {
  let found = false;
  tr.changes.iterChangedRanges((_fromA, _toA, fromB, toB) => {
    for (let pos = fromB; !found && pos <= toB;) {
      const line = tr.state.doc.lineAt(pos);
      found = /^(<{7}|\|{7}|={7}|>{7})/.test(line.text);
      pos = line.to + 1;
    }
  });
  return found;
}

/** The conflicts of the document, kept with it (the editor's banner counts them). */
export const conflictField = StateField.define<{ conflicts: Conflict[]; decorations: DecorationSet }>({
  create: (state) => (state.doc.length > MAX_SCAN ? NONE : decorate(state)),
  update: (v, tr) => {
    if (!tr.docChanged) return v;
    if (tr.state.doc.length > MAX_SCAN) return NONE;
    return v.conflicts.length || touchesMarker(tr) ? decorate(tr.state) : v;
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.decorations),
});

export const conflictMarks: Extension = [
  conflictField,
  EditorView.baseTheme({
    ".cm-conflict-marker": { backgroundColor: "color-mix(in srgb, var(--color-text) 6%, transparent)", color: "var(--color-text-muted)" },
    ".cm-conflict-ours": { backgroundColor: "color-mix(in srgb, var(--color-accent) 10%, transparent)" },
    ".cm-conflict-theirs": { backgroundColor: "color-mix(in srgb, var(--absinthe-syntax-type) 12%, transparent)" },
    ".cm-conflict-base": { backgroundColor: "color-mix(in srgb, var(--color-text) 3%, transparent)" },
    ".cm-conflict-actions": { display: "flex", gap: "4px", padding: "2px 0", fontFamily: "var(--font-sans)", fontSize: "11.5px" },
    ".cm-conflict-actions button": {
      border: "none", background: "transparent", color: "var(--color-text-muted)", borderRadius: "6px", padding: "1px 6px", cursor: "pointer",
    },
    ".cm-conflict-actions button:hover": { backgroundColor: "var(--color-surface-hover)", color: "var(--color-text)" },
  }),
];
