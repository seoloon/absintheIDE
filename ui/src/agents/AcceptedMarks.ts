import { RangeSet, StateEffect, StateField, type Extension } from "@codemirror/state";
import { EditorView, gutter, GutterMarker, ViewPlugin } from "@codemirror/view";
import { invoke } from "@tauri-apps/api/core";
import { tr } from "../lib/i18n.ts";

// The regions an agent's proposal was accepted into, marked in the margin (conception phase 4 §4.4): a click offers
// « Annuler l'acceptation » and « Ouvrir la session ». The core keeps the regions and moves them with the text; they are
// read again after each edit (300 ms) and when a review accepts something (`ACCEPTED_EVENT`).

export interface AcceptedRegion { id: number; session: string; lines: { start: number; end: number } }
export const ACCEPTED_EVENT = "absinthe:agent-accepted";

class Mark extends GutterMarker {
  constructor(readonly region: AcceptedRegion) { super(); }
  eq(o: Mark) { return o.region.id === this.region.id; }
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-agent-mark";
    el.title = tr("acceptedMarks.accepted_from_an_agent_proposal");
    return el;
  }
}

const setMarks = StateEffect.define<RangeSet<GutterMarker>>();
const marks = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(v, tr) {
    for (const e of tr.effects) if (e.is(setMarks)) return e.value;
    return tr.docChanged ? v.map(tr.changes) : v;
  },
});

/** `menu(event, region)`: the click on a mark. */
export function acceptedMarks(windowLabel: string, path: string, menu: (e: MouseEvent, r: AcceptedRegion) => void): Extension {
  const sync = ViewPlugin.define((view) => {
    let alive = true;
    let timer = 0;
    const read = () => {
      void invoke<AcceptedRegion[]>("proposals_accepted", { window: windowLabel, path }).then((regions) => {
        if (!alive) return;
        const doc = view.state.doc;
        const dots = regions.filter((r) => r.lines.start < doc.lines).map((r) => new Mark(r).range(doc.line(r.lines.start + 1).from));
        view.dispatch({ effects: setMarks.of(RangeSet.of(dots, true)) });
      }, () => {});
    };
    const later = () => { window.clearTimeout(timer); timer = window.setTimeout(read, 300); };
    window.addEventListener(ACCEPTED_EVENT, later);
    queueMicrotask(read);
    return {
      update: (u) => { if (u.docChanged) later(); },
      destroy: () => { alive = false; window.clearTimeout(timer); window.removeEventListener(ACCEPTED_EVENT, later); },
    };
  });
  return [
    marks, sync,
    gutter({
      class: "cm-agent-marks",
      markers: (v) => v.state.field(marks),
      domEventHandlers: {
        mousedown: (_v, block, e) => {
          const it = _v.state.field(marks).iter(block.from);
          // `iter` finds the next mark: only one on the clicked line counts.
          const at = it.value;
          if (!(at instanceof Mark) || it.from !== block.from || (e as MouseEvent).button !== 0) return false;
          menu(e as MouseEvent, at.region);
          return true;
        },
      },
    }),
    EditorView.baseTheme({
      ".cm-agent-marks .cm-gutterElement": { width: "10px", display: "flex", alignItems: "center", justifyContent: "center", cursor: "pointer" },
      ".cm-agent-mark": { width: "4px", height: "14px", borderRadius: "2px", background: "var(--color-accent)", display: "block" },
    }),
  ];
}
