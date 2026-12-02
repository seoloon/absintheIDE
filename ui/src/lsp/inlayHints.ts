import { StateEffect, type Extension, type Text } from "@codemirror/state";
import { Decoration, ViewPlugin, WidgetType, type DecorationSet, type EditorView, type ViewUpdate } from "@codemirror/view";
import { LSPPlugin, type LSPClient } from "@codemirror/lsp-client";
import { offsetOf } from "./diagnostics";
import { settings, subscribeSettings } from "../lib/settings";

// Inlay hints (types, parameter names) of the visible lines, asked 300 ms after the last keystroke or
// scroll, again when the server says they changed (`workspace/inlayHint/refresh`). Setting « Indices en ligne ».

interface Position { line: number; character: number }
interface InlayHint { position: Position; label: string | { value: string }[]; kind?: number; paddingLeft?: boolean; paddingRight?: boolean }

const DELAY = 300;
const PARAMETER = 2;

class HintWidget extends WidgetType {
  constructor(readonly text: string, readonly left: boolean, readonly right: boolean) { super(); }
  eq(o: HintWidget) { return o.text === this.text && o.left === this.left && o.right === this.right; }
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-lsp-inlay-hint";
    el.textContent = this.text;
    if (this.left) el.style.marginLeft = "0.5ch";
    if (this.right) el.style.marginRight = "0.5ch";
    return el;
  }
  ignoreEvent() { return false; }
}

function decorations(doc: Text, hints: InlayHint[]): DecorationSet {
  return Decoration.set(hints.map((h) => {
    const text = typeof h.label === "string" ? h.label : h.label.map((p) => p.value).join("");
    // A parameter name stands before its argument (the cursor at that place shows after it); a type after its binding.
    return Decoration.widget({ widget: new HintWidget(text, !!h.paddingLeft, !!h.paddingRight), side: h.kind === PARAMETER ? -1 : 1 }).range(offsetOf(doc, h.position));
  }), true);
}

const redraw = StateEffect.define<null>();
/** The editors showing hints, to ask again on `workspace/inlayHint/refresh`. */
const live = new Set<{ view: EditorView; schedule: (ms: number) => void }>();

/** The server's hints are out of date (called from the client's notification handler). */
export function refreshInlayHints(client: LSPClient) {
  for (const p of live) if (LSPPlugin.get(p.view)?.client === client) p.schedule(0);
}

export const inlayHints: Extension = ViewPlugin.fromClass(class {
  decorations: DecorationSet = Decoration.none;
  timer: ReturnType<typeof setTimeout> | undefined;
  alive = true;
  off: () => void;

  constructor(readonly view: EditorView) {
    live.add(this);
    // Turning the setting on or off applies at once.
    this.off = subscribeSettings(() => this.schedule(0));
    this.schedule(DELAY);
  }

  update(u: ViewUpdate) {
    if (u.docChanged) this.decorations = this.decorations.map(u.changes);
    if (u.docChanged || u.viewportChanged) this.schedule(DELAY);
  }

  schedule(ms: number) {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.fetch(), ms);
  }

  async fetch() {
    const plugin = LSPPlugin.get(this.view);
    if (!plugin) return;
    await plugin.client.initializing.catch(() => null);
    const hints = settings().inlayHints && plugin.client.serverCapabilities?.inlayHintProvider ? await this.ask(plugin) : [];
    // `null`: the text changed meanwhile, the request of that keystroke answers.
    if (hints === null || !this.alive) return;
    this.decorations = decorations(this.view.state.doc, hints);
    this.view.dispatch({ effects: redraw.of(null) });
  }

  async ask(plugin: LSPPlugin): Promise<InlayHint[] | null> {
    const { view } = this;
    plugin.client.sync();
    const doc = view.state.doc;
    const { from, to } = view.viewport;
    const params = { textDocument: { uri: plugin.uri }, range: { start: plugin.toPosition(from), end: plugin.toPosition(to) } };
    try {
      const hints = await plugin.client.request<typeof params, InlayHint[] | null>("textDocument/inlayHint", params);
      return view.state.doc === doc ? hints ?? [] : null;
    } catch {
      return null; // ContentModified, server still loading: the next request answers
    }
  }

  destroy() {
    this.alive = false;
    clearTimeout(this.timer);
    live.delete(this);
    this.off();
  }
}, { decorations: (p) => p.decorations });
