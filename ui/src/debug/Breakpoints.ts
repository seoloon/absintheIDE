import { RangeSet, StateEffect, type Range, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, gutter, GutterMarker, ViewPlugin, type DecorationSet } from "@codemirror/view";
import type { Breakpoint } from "../lib/core";
import { editorShortcuts } from "../workbench/editorKeys";
import { debugView, samePath, subscribeDebug, verification, type DebugView } from "./session";
import { tr } from "../lib/i18n.ts";

// Breakpoints in the gutter (a click or F9 adds / removes one; right-click: its menu) and the line where the program
// stopped. The core keeps the breakpoints and moves them with the text; this only draws them, mapped through local
// edits until the core's next word.

class Dot extends GutterMarker {
  constructor(readonly bp: Breakpoint, readonly state: string, readonly message?: string) { super(); }
  eq(o: Dot) { return o.bp.line === this.bp.line && o.bp.condition === this.bp.condition && o.state === this.state && o.message === this.message; }
  toDOM() {
    const el = document.createElement("span");
    el.className = `cm-breakpoint cm-breakpoint-${this.state}${this.bp.condition ? " cm-breakpoint-condition" : ""}`;
    const parts = [this.state === "unverified" ? tr("breakpoints.unbound_breakpoint") : tr("breakpoints.breakpoint")];
    if (this.bp.condition) parts.push(`si ${this.bp.condition}`);
    if (this.message) parts.push(this.message);
    el.title = parts.join(" · ");
    return el;
  }
}

/** The arrow of the current line, in the same gutter (a breakpoint there stays visible under it). */
class Here extends GutterMarker {
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-debug-here";
    el.title = tr("breakpoints.stopped_here");
    return el;
  }
}
const here = new Here();

const setMarks = StateEffect.define<{ dots: RangeSet<GutterMarker>; line: DecorationSet }>();
const marks = StateField.define<{ dots: RangeSet<GutterMarker>; line: DecorationSet }>({
  create: () => ({ dots: RangeSet.empty, line: Decoration.none }),
  update(v, tr) {
    for (const e of tr.effects) if (e.is(setMarks)) return e.value;
    return tr.docChanged ? { dots: v.dots.map(tr.changes), line: v.line.map(tr.changes) } : v;
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.line),
});

const currentLine = Decoration.line({ class: "cm-debug-line" });

function build(view: EditorView, path: string, v: DebugView) {
  const doc = view.state.doc;
  const list = [...v.breakpoints].find(([p]) => samePath(p, path))?.[1] ?? [];
  const at = v.location && samePath(v.location.path, path) && v.location.line <= doc.lines ? doc.line(v.location.line).from : null;
  const dots: Range<GutterMarker>[] = list
    .filter((b) => b.line <= doc.lines)
    .map((b) => {
      const ver = verification(v, path, b.line);
      return new Dot(b, ver.state, ver.message).range(doc.line(b.line).from);
    });
  if (at != null) dots.push(here.range(at));
  return { dots: RangeSet.of(dots, true), line: at != null ? Decoration.set([currentLine.range(at)]) : Decoration.none };
}

/** `toggle`: add / remove the breakpoint at a line (1-based); `menu`: right-click in the gutter. */
export function breakpointsGutter(path: string, toggle: (line: number) => void, menu: (e: MouseEvent, line: number, bp: Breakpoint | undefined) => void): Extension {
  const sync = ViewPlugin.define((view) => {
    let last: DebugView | null = null;
    let seen = -1;
    let alive = true;
    const update = () => {
      const v = debugView();
      if (!alive || v === last) return;
      last = v;
      view.dispatch({ effects: setMarks.of(build(view, path, v)) });
      // A new stop (or frame chosen) in this file: brought into view.
      const loc = v.location;
      if (loc && loc.seq !== seen && samePath(loc.path, path) && loc.line <= view.state.doc.lines) {
        seen = loc.seq;
        view.dispatch({ effects: EditorView.scrollIntoView(view.state.doc.line(loc.line).from, { y: "center" }) });
      }
    };
    // Not inside the constructor's update cycle.
    queueMicrotask(update);
    const off = subscribeDebug(() => queueMicrotask(update));
    return { destroy: () => { alive = false; off(); } };
  });
  const lineOf = (view: EditorView, from: number) => view.state.doc.lineAt(from).number;
  const bpAt = (line: number) => [...debugView().breakpoints].find(([p]) => samePath(p, path))?.[1].find((b) => b.line === line);
  return [
    marks,
    sync,
    editorShortcuts({ toggleBreakpoint: (v) => toggle(lineOf(v, v.state.selection.main.head)) }),
    gutter({
      class: "cm-breakpoints",
      markers: (v) => v.state.field(marks).dots,
      initialSpacer: () => new Dot({ line: 0 }, "idle"),
      domEventHandlers: {
        mousedown: (v, block, e) => {
          if ((e as MouseEvent).button !== 0) return false;
          toggle(lineOf(v, block.from));
          return true;
        },
        contextmenu: (v, block, e) => {
          e.preventDefault();
          e.stopPropagation(); // not the editor's own menu
          const line = lineOf(v, block.from);
          menu(e as MouseEvent, line, bpAt(line));
          return true;
        },
      },
    }),
  ];
}
