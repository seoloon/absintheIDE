import { StateEffect, StateField } from "@codemirror/state";
import { showPanel, type Command, type EditorView, type Panel } from "@codemirror/view";
import { LSPPlugin } from "@codemirror/lsp-client";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { core } from "../lib/core";
import { offsetOf } from "./diagnostics";
import { normalizeUri, openView, uriToPath } from "./workspace";
import { tr } from "../lib/i18n.ts";

// The library's `findReferences` keeps only files open in the window (its position mapping throws for the
// others): this one lists every reference, with the line read from the core for closed files.

interface Position { line: number; character: number }
interface Range { start: Position; end: Position }
interface FileRefs { uri: string; name: string; refs: { range: Range; text: string }[] }

type PanelMaker = ((view: EditorView) => Panel) | null;
const setPanel = StateEffect.define<PanelMaker>();

/** The references list under the editor (same look as the library's panel). */
export const referencesPanel = StateField.define<PanelMaker>({
  create: () => null,
  update: (value, tr) => tr.effects.reduce<PanelMaker>((v, e) => (e.is(setPanel) ? e.value : v), value),
  provide: (f) => showPanel.from(f),
});

export const closeReferences: Command = (view) => {
  if (!view.state.field(referencesPanel, false)) return false;
  view.dispatch({ effects: setPanel.of(null) });
  view.focus();
  return true;
};

/** Text of `lines` of a file: from its editor in this window, else from the core (open document or disk). */
async function lineTexts(uri: string, lines: number[]): Promise<string[]> {
  const v = openView(uri);
  if (v) return lines.map((l) => (l < v.state.doc.lines ? v.state.doc.line(l + 1).text : ""));
  return core.lspLines(getCurrentWebviewWindow().label, uriToPath(uri), lines).catch(() => lines.map(() => ""));
}

async function groupByFile(locations: { uri: string; range: Range }[]): Promise<FileRefs[]> {
  const byUri = new Map<string, Range[]>();
  for (const l of locations) {
    const u = normalizeUri(l.uri);
    byUri.set(u, [...(byUri.get(u) ?? []), l.range]);
  }
  const paths = [...byUri.keys()].map(uriToPath);
  // Names relative to the folder every file shares (the file name alone when there is one file).
  const common = paths.reduce((p, q) => { let i = 0; while (i < p.length && p[i] === q[i]) i++; return p.slice(0, i); }, paths[0] ?? "");
  const cut = Math.max(common.lastIndexOf("\\"), common.lastIndexOf("/")) + 1;
  return Promise.all([...byUri].map(async ([uri, ranges], i) => {
    ranges.sort((a, b) => a.start.line - b.start.line || a.start.character - b.start.character);
    const texts = await lineTexts(uri, ranges.map((r) => r.start.line));
    return { uri, name: paths[i].slice(cut), refs: ranges.map((range, j) => ({ range, text: texts[j] ?? "" })) };
  }));
}

async function go(view: EditorView, uri: string, range: Range) {
  const plugin = LSPPlugin.get(view);
  const target = plugin && normalizeUri(uri) !== normalizeUri(plugin.uri) ? await plugin.client.workspace.displayFile(uri) : view;
  if (!target) return;
  target.focus();
  target.dispatch({ selection: { anchor: offsetOf(target.state.doc, range.start) }, scrollIntoView: true });
}

function makePanel(files: FileRefs[]): (view: EditorView) => Panel {
  return (view) => {
    const dom = document.createElement("div");
    dom.className = "cm-lsp-reference-panel";
    dom.tabIndex = 0;
    dom.setAttribute("role", "listbox");
    dom.setAttribute("aria-label", tr("references.references"));
    const options: { el: HTMLElement; uri: string; range: Range }[] = [];
    let selected = 0;
    const select = (i: number) => {
      options[selected]?.el.removeAttribute("aria-selected");
      selected = i;
      options[i]?.el.setAttribute("aria-selected", "true");
      options[i]?.el.scrollIntoView({ block: "nearest" });
    };
    if (!files.length) dom.textContent = tr("references.no_reference_found");
    for (const f of files) {
      const header = dom.appendChild(document.createElement("div"));
      header.className = "cm-lsp-reference-file";
      header.textContent = f.name;
      for (const { range, text } of f.refs) {
        const el = dom.appendChild(document.createElement("div"));
        el.className = "cm-lsp-reference";
        el.setAttribute("role", "option");
        const num = el.appendChild(document.createElement("span"));
        num.className = "cm-lsp-reference-line";
        num.textContent = `${range.start.line + 1}: `.padStart(6);
        const s = range.start.character;
        const e = range.end.line === range.start.line ? range.end.character : text.length;
        el.append(text.slice(Math.max(0, s - 50), s).trimStart());
        el.appendChild(document.createElement("strong")).textContent = text.slice(s, e);
        el.append(text.slice(e, e + 100));
        const i = options.push({ el, uri: f.uri, range }) - 1;
        el.addEventListener("click", () => { select(i); void go(view, f.uri, range); });
      }
    }
    select(0);
    dom.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") closeReferences(view);
      else if (ev.key === "ArrowDown" && options.length) select((selected + 1) % options.length);
      else if (ev.key === "ArrowUp" && options.length) select((selected - 1 + options.length) % options.length);
      else if (ev.key === "Enter" && options[selected]) void go(view, options[selected].uri, options[selected].range);
      else return;
      ev.preventDefault();
    });
    return { dom, mount: () => dom.focus() };
  };
}

/** Maj+F12: every reference of the symbol at the cursor, grouped by file; a click opens the file there. */
export const findReferences: Command = (view) => {
  const plugin = LSPPlugin.get(view);
  if (!plugin || plugin.client.serverCapabilities?.referencesProvider === false) return false;
  plugin.client.sync();
  const params = { textDocument: { uri: plugin.uri }, position: plugin.toPosition(view.state.selection.main.head), context: { includeDeclaration: true } };
  plugin.client.request<typeof params, { uri: string; range: Range }[] | null>("textDocument/references", params)
    .then((locations) => groupByFile(locations ?? []))
    .then(
      (files) => view.dispatch({ effects: setPanel.of(makePanel(files)) }),
      // ContentModified (-32801): the text changed or the server is still loading; asking again is enough.
      (e) => { if (e?.code !== -32801) plugin.reportError(tr("references.cannot_search_references"), e); },
    );
  return true;
};
