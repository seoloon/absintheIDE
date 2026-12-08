import type { ChangeDesc, Text } from "@codemirror/state";
import { insertCompletionText, pickedCompletion, snippet, startCompletion, type Completion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { LSPPlugin, showSignatureHelp } from "@codemirror/lsp-client";

// The language servers' completion, in place of @codemirror/lsp-client's `serverCompletionSource`, which inserts
// every item of a merged multi-server list over the first item's range, never asks `completionItem/resolve`
// (vtsls's automatic imports and documentation, rust-analyzer's lazy imports) and drops a snippet's imports.

interface Position { line: number; character: number }
interface Range { start: Position; end: Position }
interface TextEdit { range: Range; newText: string }
interface MarkupContent { kind: "markdown" | "plaintext"; value: string }
export interface LspItem {
  label: string;
  labelDetails?: { detail?: string; description?: string };
  kind?: number;
  detail?: string;
  documentation?: string | MarkupContent;
  sortText?: string;
  filterText?: string;
  insertText?: string;
  insertTextFormat?: number;
  textEdit?: TextEdit | { newText: string; insert: Range; replace: Range };
  textEditText?: string;
  additionalTextEdits?: TextEdit[];
  commitCharacters?: string[];
  command?: { command: string };
  data?: unknown;
}
export interface LspList {
  isIncomplete?: boolean;
  items: LspItem[];
  itemDefaults?: { editRange?: Range | { insert: Range; replace: Range }; insertTextFormat?: number };
}

const KIND: Record<number, string> = {
  1: "text", 2: "method", 3: "function", 4: "class", 5: "property", 6: "variable", 7: "class", 8: "interface", 9: "namespace",
  10: "property", 11: "keyword", 12: "constant", 13: "constant", 14: "keyword", 16: "constant", 20: "constant", 21: "constant",
  22: "class", 25: "type",
};

/** LSP snippets in CodeMirror's syntax: no backslash escapes, `$1` written `${1}`. */
export const toSnippet = (text: string) => text.replace(/\\([$}\\])|\$(\d+)/g, (_m, esc, field) => esc || `\${${field}}`);

/** The server that gave an item, as the core's channel tags it (`absintheServer`): 0 for a single server. */
const serverOf = (item: LspItem) => (item.data as { absintheServer?: number } | undefined)?.absintheServer ?? 0;

function rangeOf(item: LspItem, list: LspList): Range | undefined {
  const edit = item.textEdit;
  if (edit) return "range" in edit ? edit.range : edit.insert;
  const d = list.itemDefaults?.editRange;
  return d && ("insert" in d ? d.insert : d);
}

/** Non-word prefixes of the items (`@`, `:`, `<`): typed before the word, the list stays valid. */
function validFor(texts: string[]): RegExp {
  const prefixes = [...new Set(texts.filter((t) => !/^\w/.test(t)).map((t) => /^[^\w]*/.exec(t)![0]))];
  if (!prefixes.length) return /^\w*$/;
  return new RegExp(`^(?:${prefixes.map((p) => p.replace(/[^\w\s]/g, "\\$&")).join("|")})?\\w*$`);
}

export interface Placed {
  from: number;
  to: number;
  /** Per item: its text, whether it is a snippet, and its own range when it is not the list's. */
  items: { item: LspItem; text: string; snippet: boolean; own?: { from: number; to: number } }[];
  validFor?: RegExp;
}

/** `list` placed in `doc` (cursor at `pos`): the range most items replace is the list's (`word` without any); an
 * item with another range keeps its own. `offset` reads an LSP position in `doc` (null: outside it). */
export function placeList(list: LspList, doc: Text, pos: number, word: { from: number; to: number } | null, offset: (p: Position) => number | null): Placed {
  const ranges = list.items.map((item) => {
    const r = rangeOf(item, list);
    const from = r ? offset(r.start) : null, to = r ? offset(r.end) : null;
    return from != null && to != null && from <= pos && from <= to && to <= doc.length ? { from, to } : undefined;
  });
  const counts = new Map<string, number>();
  for (const r of ranges) if (r) counts.set(`${r.from}:${r.to}`, (counts.get(`${r.from}:${r.to}`) ?? 0) + 1);
  const common = [...counts].sort((a, b) => b[1] - a[1])[0]?.[0].split(":").map(Number);
  const [from, to] = common ?? (word ? [word.from, word.to] : [pos, pos]);
  const items = list.items.map((item, i) => {
    const text = item.textEdit?.newText ?? item.textEditText ?? item.insertText ?? item.label;
    const r = ranges[i];
    return { item, text, snippet: (item.insertTextFormat ?? list.itemDefaults?.insertTextFormat) === 2, own: r && (r.from !== from || r.to !== to) ? r : undefined };
  });
  return { from, to, items, validFor: list.isIncomplete ? undefined : validFor(items.map((i) => i.text)) };
}

/** An item's extra edits (automatic import) that end before `before`, placed in the current text through `since`
 * (changes after the request). Others are left out: none of the shipped servers sends any after the cursor. */
export function placeEdits(edits: TextEdit[] | undefined, before: number, since: ChangeDesc | null, offset: (p: Position) => number | null) {
  return (edits ?? []).flatMap((e) => {
    let from = offset(e.range.start), to = offset(e.range.end);
    if (from == null || to == null || (since && since.touchesRange(from, to))) return [];
    if (since) [from, to] = [since.mapPos(from, -1), since.mapPos(to, 1)];
    return to <= before ? [{ from, to, insert: e.newText }] : [];
  });
}

function docNode(plugin: LSPPlugin, item: LspItem): Node | null {
  if (!item.documentation && !item.detail) return null;
  const elt = document.createElement("div");
  elt.className = "cm-lsp-documentation cm-lsp-completion-documentation";
  // docToHTML goes through the client's `sanitizeHTML` (ui/src/lsp/sanitize.ts).
  const detail = item.detail ? plugin.docToHTML({ kind: "markdown", value: "```\n" + item.detail + "\n```" }) : "";
  elt.innerHTML = detail + (item.documentation ? plugin.docToHTML(item.documentation) : "");
  return elt;
}

/** The completion source of an editor with language servers. */
export async function lspCompletion(ctx: CompletionContext): Promise<CompletionResult | null> {
  const plugin = ctx.view && LSPPlugin.get(ctx.view);
  const caps = plugin?.client.serverCapabilities?.completionProvider;
  if (!plugin || !caps) return null;
  const typed = ctx.state.sliceDoc(ctx.pos - 1, ctx.pos);
  const trigger = !ctx.explicit && !!caps.triggerCharacters?.includes(typed);
  if (!ctx.explicit && !trigger && !/[a-zA-Z_]/.test(typed)) return null;
  plugin.client.sync();
  const doc = ctx.state.doc;
  const params = { position: plugin.toPosition(ctx.pos, doc), textDocument: { uri: plugin.uri }, context: trigger ? { triggerKind: 2, triggerCharacter: typed } : { triggerKind: 1 } };
  ctx.addEventListener("abort", () => plugin.client.cancelRequest(params));
  let answer: LspList | LspItem[] | null;
  try {
    answer = await plugin.client.request<typeof params, LspList | LspItem[] | null>("textDocument/completion", params);
  } catch (e) {
    if ((e as { code?: number }).code === -32800) return null; // cancelled
    throw e;
  }
  if (!answer) return null;
  const list: LspList = Array.isArray(answer) ? { items: answer } : answer;
  const offset = (p: Position) => { try { return plugin.fromPosition(p, doc); } catch { return null; } };
  const placed = placeList(list, doc, ctx.pos, ctx.state.wordAt(ctx.pos), offset);
  let since: ChangeDesc | null = null; // the changes since the request, while the list is open
  const resolved = new Map<LspItem, Promise<LspItem>>();
  const resolvable = (item: LspItem) => !!caps.resolveProvider && item.data !== undefined;
  const resolve = (item: LspItem): Promise<LspItem> => {
    let r = resolved.get(item);
    if (!r) resolved.set(item, r = plugin.client.request<LspItem, LspItem | null>("completionItem/resolve", item).then((x) => x ?? item, () => item));
    return r;
  };
  const options: Completion[] = placed.items.map(({ item, text, snippet: isSnippet, own }) => ({
    label: item.filterText ?? item.label,
    displayLabel: item.label + (item.labelDetails?.detail ?? ""),
    detail: item.labelDetails?.description ?? item.detail,
    type: item.kind ? KIND[item.kind] : undefined,
    // The servers in `languages.toml` order, each in its own order: their sort keys do not compare across servers.
    sortText: String(serverOf(item)).padStart(2, "0") + (item.sortText ?? item.label),
    commitCharacters: item.commitCharacters,
    info: item.documentation || !resolvable(item) ? () => docNode(plugin, item) : () => resolve(item).then((r) => docNode(plugin, r)),
    apply: (view, completion, from, to) => {
      if (own) [from, to] = [since ? since.mapPos(own.from, -1) : own.from, Math.max(to, since ? since.mapPos(own.to, 1) : own.to)];
      const now = placeEdits(item.additionalTextEdits, from, since, offset);
      if (isSnippet) {
        snippet(toSnippet(text))(view, completion, from, to);
        if (now.length) view.dispatch({ changes: now, userEvent: "input.complete" });
      } else {
        view.dispatch({ ...insertCompletionText(view.state, text, from, to), annotations: pickedCompletion.of(completion) }, { changes: now });
      }
      // Imports that need resolving: added when the server answers, above the insertion (unchanged by typing after it).
      // shortcut: an edit made elsewhere above the insertion before the answer (a few ms) would shift them; track the
      // view's changes if that is ever seen.
      if (!item.additionalTextEdits && resolvable(item)) {
        const at = since; // edits are mapped as when the item was applied
        void resolve(item).then((r) => {
          const late = placeEdits(r.additionalTextEdits, from, at, offset);
          if (late.length && LSPPlugin.get(view)) view.dispatch({ changes: late, userEvent: "input.complete" });
        });
      }
      if (item.command?.command === "editor.action.triggerParameterHints") showSignatureHelp(view);
      else if (item.command?.command === "editor.action.triggerSuggest") startCompletion(view);
    },
  }));
  // A range that starts before the word (Tailwind's `hover:fle`) stays valid while the word goes on.
  const prefix = doc.sliceString(placed.from, ctx.pos), valid = placed.validFor;
  return {
    from: placed.from,
    to: placed.to,
    options,
    validFor: valid && ((text: string) => valid.test(text) || (text.startsWith(prefix) && /^\w*$/.test(text.slice(prefix.length)))),
    // Called as the user types while the list stays valid (CodeMirror maps the list's range itself).
    map(result, changes) {
      since = since ? since.composeDesc(changes) : changes;
      return result;
    },
  };
}
