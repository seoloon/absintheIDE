import { RangeSet, StateEffect, StateField, type Extension } from "@codemirror/state";
import { gutter, GutterMarker, ViewPlugin, type EditorView, type ViewUpdate } from "@codemirror/view";
import { LSPPlugin } from "@codemirror/lsp-client";
import { tr } from "../lib/i18n.ts";

// « Exécuter / Tester » (jet-01 ▶): rust-analyzer's `experimental/runnables` of the file, asked 1 s after the last
// keystroke, shown as ▶ in the gutter of `fn main`, `#[test]`, test modules and benches. A click opens their menu.

interface Position { line: number; character: number }
/** rust-analyzer's `Runnable` (kind `cargo`; `shell` ones are not shown). */
export interface Runnable {
  label: string;
  kind: string;
  location?: { targetRange: { start: Position }; targetSelectionRange?: { start: Position } };
  args: { cwd?: string; workspaceRoot?: string; cargoArgs: string[]; cargoExtraArgs?: string[]; executableArgs?: string[] };
}

/** What the core types in a terminal: `cargo` + `args`, in `cwd`. */
// shortcut: the runnable's `environment` and `overrideCargo` are ignored (rust-analyzer sets none by default);
// pass them when users configure `runnables.extraEnv` (Phase 3 settings).
export function runnableCommand(r: Runnable): { args: string[]; cwd?: string } {
  const exe = r.args.executableArgs ?? [];
  return { args: [...r.args.cargoArgs, ...(r.args.cargoExtraArgs ?? []), ...(exe.length ? ["--", ...exe] : [])], cwd: r.args.cwd ?? r.args.workspaceRoot };
}

/** The menu's word for a runnable: « Exécuter » (`cargo run`), « Tester », « Mesurer » (bench). */
export function runnableVerb(r: Runnable): string {
  const sub = r.args.cargoArgs[0];
  return sub === "run" ? tr("runnables.run") : sub === "bench" ? tr("runnables.bench") : tr("runnables.test");
}

class RunMarker extends GutterMarker {
  readonly runnables: Runnable[];
  constructor(runnables: Runnable[]) { super(); this.runnables = runnables; }
  eq(o: RunMarker) { return o.runnables === this.runnables; }
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-runnable";
    el.title = this.runnables.map(runnableVerb).filter((v, i, all) => all.indexOf(v) === i).join(" / ");
    el.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4.5v15l12-7.5Z"/></svg>';
    return el;
  }
}

const setRunnables = StateEffect.define<RangeSet<RunMarker>>();
const markers = StateField.define<RangeSet<RunMarker>>({
  create: () => RangeSet.empty,
  update(set, tr) {
    for (const e of tr.effects) if (e.is(setRunnables)) return e.value;
    return tr.docChanged ? set.map(tr.changes) : set;
  },
});

const DELAY = 1000;
const RETRY = 3000;
const RETRIES = 20;

const fetcher = ViewPlugin.fromClass(class {
  timer: ReturnType<typeof setTimeout> | undefined;
  alive = true;
  retries = 0;
  readonly view: EditorView;

  constructor(view: EditorView) { this.view = view; this.schedule(0); }

  update(u: ViewUpdate) {
    if (u.docChanged) { this.retries = 0; this.schedule(DELAY); }
  }

  schedule(ms: number) {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.fetch(), ms);
  }

  async fetch() {
    const plugin = LSPPlugin.get(this.view);
    if (!plugin) return;
    await plugin.client.initializing.catch(() => null);
    plugin.client.sync();
    const doc = this.view.state.doc;
    let list: Runnable[] | null = null;
    try {
      list = await plugin.client.request<object, Runnable[] | null>("experimental/runnables", { textDocument: { uri: plugin.uri } });
    } catch { /* still loading the workspace: retried below */ }
    if (!this.alive || this.view.state.doc !== doc) return;
    // shortcut: rust-analyzer answers nothing (or an error) until it has loaded the workspace; asked again every 3 s
    // for a minute. Upgrade to a refresh on its `experimental/serverStatus` when windows receive it.
    if (!list?.length && this.retries++ < RETRIES) this.schedule(RETRY);
    const byLine = new Map<number, Runnable[]>();
    for (const r of list ?? []) {
      if (r.kind !== "cargo" || !r.location) continue;
      const line = (r.location.targetSelectionRange ?? r.location.targetRange).start.line;
      if (line < doc.lines) byLine.set(line, [...(byLine.get(line) ?? []), r]);
    }
    const set = RangeSet.of([...byLine].sort((a, b) => a[0] - b[0]).map(([line, rs]) => new RunMarker(rs).range(doc.line(line + 1).from)));
    this.view.dispatch({ effects: setRunnables.of(set) });
  }

  destroy() {
    this.alive = false;
    clearTimeout(this.timer);
  }
});

/** ▶ in the gutter of each runnable line (rust-analyzer only); `open`: its menu at the mouse, on click or right-click. */
export function runnables(open: (e: MouseEvent, runnables: Runnable[]) => void): Extension {
  const onMouse = (view: EditorView, line: { from: number }, e: Event) => {
    let found: Runnable[] | null = null;
    view.state.field(markers).between(line.from, line.from, (_f, _t, m) => { found = m.runnables; });
    if (!found) return false;
    e.preventDefault();
    e.stopPropagation(); // not the editor's own right-click menu
    open(e as MouseEvent, found);
    return true;
  };
  return [
    markers,
    fetcher,
    gutter({
      class: "cm-runnables",
      markers: (v) => v.state.field(markers),
      initialSpacer: () => new RunMarker([]),
      domEventHandlers: { mousedown: (v, line, e) => (e as MouseEvent).button === 0 && onMouse(v, line, e), contextmenu: onMouse },
    }),
  ];
}
