import { StateEffect, type Extension, type Text } from "@codemirror/state";
import { Decoration, ViewPlugin, type DecorationSet, type EditorView, type ViewUpdate } from "@codemirror/view";
import { LSPPlugin } from "@codemirror/lsp-client";
import { offsetOf } from "./diagnostics.ts";

// Semantic colouring, only for `.slint` (no Lezer grammar for it): the server's tokens of the whole file, asked
// 300 ms after the last keystroke, drawn as `cm-sem-<type>` marks (colours in `cmTheme`).

export interface Token { line: number; character: number; length: number; type: string }

/** LSP's relative encoding (5 numbers per token: line delta, start delta — from the previous token on the same line,
 * else from the line start —, length, type index, modifiers) to absolute positions; types outside `types` left out. */
export function decodeTokens(data: number[], types: string[]): Token[] {
  const out: Token[] = [];
  let line = 0;
  let character = 0;
  for (let i = 0; i + 4 < data.length; i += 5) {
    if (data[i]) character = 0;
    line += data[i];
    character += data[i + 1];
    const type = types[data[i + 3]];
    if (type) out.push({ line, character, length: data[i + 2], type });
  }
  return out;
}

function decorations(doc: Text, tokens: Token[]): DecorationSet {
  return Decoration.set(tokens.flatMap((t) => {
    const from = offsetOf(doc, t);
    const to = Math.min(from + t.length, doc.length);
    return from < to ? [Decoration.mark({ class: `cm-sem-${t.type}` }).range(from, to)] : [];
  }), true);
}

const DELAY = 300;
const redraw = StateEffect.define<null>();

export const semanticTokens: Extension = ViewPlugin.fromClass(class {
  decorations: DecorationSet = Decoration.none;
  timer: ReturnType<typeof setTimeout> | undefined;
  alive = true;
  view: EditorView;

  constructor(view: EditorView) {
    this.view = view;
    this.schedule(0);
  }

  update(u: ViewUpdate) {
    if (!u.docChanged) return;
    this.decorations = this.decorations.map(u.changes);
    this.schedule(DELAY);
  }

  schedule(ms: number) {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.fetch(), ms);
  }

  async fetch() {
    const plugin = LSPPlugin.get(this.view);
    if (!plugin) return;
    await plugin.client.initializing.catch(() => null);
    const legend = (plugin.client.serverCapabilities?.semanticTokensProvider as { legend?: { tokenTypes: string[] } } | undefined)?.legend;
    if (!legend || !this.alive) return;
    plugin.client.sync();
    const doc = this.view.state.doc;
    let result: { data: number[] } | null;
    try {
      result = await plugin.client.request<unknown, { data: number[] } | null>("textDocument/semanticTokens/full", { textDocument: { uri: plugin.uri } });
    } catch {
      return; // ContentModified, server still loading: the next keystroke asks again
    }
    // Typed meanwhile: the request of that keystroke answers.
    if (!this.alive || this.view.state.doc !== doc) return;
    this.decorations = decorations(doc, decodeTokens(result?.data ?? [], legend.tokenTypes));
    this.view.dispatch({ effects: redraw.of(null) });
  }

  destroy() {
    this.alive = false;
    clearTimeout(this.timer);
  }
}, { decorations: (p) => p.decorations });
