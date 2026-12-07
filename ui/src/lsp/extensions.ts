import { Prec, type Extension } from "@codemirror/state";
import { keymap, type Command, type EditorView } from "@codemirror/view";
import { getIndentUnit, indentUnit } from "@codemirror/language";
import { autocompletion, completeFromList, startCompletion, type Completion, type CompletionContext, type CompletionResult, type CompletionSource } from "@codemirror/autocomplete";
import { formatDocument, hoverTooltips, jumpToDefinition, LSPPlugin, serverCompletionSource, showSignatureHelp, signatureHelp, type LSPClient } from "@codemirror/lsp-client";
import type { DialogsValue } from "@coresys/cscl-ui";
import { closeReferences, findReferences, referencesPanel } from "./references";
import { lspDialogs, renameSymbol } from "./rename";
import { codeActions, quickFix } from "./codeActions";
import { inlayHints } from "./inlayHints";
import { editorShortcuts } from "../workbench/editorKeys";
import { lspReport, type LspReport } from "./clients";
import { tr } from "../lib/i18n.ts";

export type LspCommandId = "completion" | "signature" | "definition" | "references" | "format" | "rename" | "quickFix";

/** Editor commands bound to `BINDINGS` (keys) and to the menus (Alt+Entrée is every editor's: `quickActions`). */
export const lspCommands: Record<LspCommandId, Command> = {
  completion: startCompletion,
  signature: showSignatureHelp,
  definition: jumpToDefinition,
  references: findReferences,
  format: formatDocument,
  rename: renameSymbol,
  quickFix,
};

/** What an editor gets from its language servers `servers` (`id@root`, behind the client's channel): completion,
 * hover, signature, navigation, formatting, rename, code actions, inlay hints. `dialogs`: where rename asks the
 * user; `report`: where failures are shown. */
/** The server's completions replace the language's own (CSS properties were listed twice), except when it has none
 * (starting, failed, without completion, nothing here): then the language's own sources, the first that has some. */
async function completion(ctx: CompletionContext): Promise<CompletionResult | null> {
  const plugin = ctx.view && LSPPlugin.get(ctx.view);
  if (plugin?.client.serverCapabilities?.completionProvider) {
    const result = await serverCompletionSource(ctx);
    if (result?.options.length) return result;
  }
  for (const data of ctx.state.languageDataAt<CompletionSource | readonly (string | Completion)[]>("autocomplete", ctx.pos)) {
    const result = await (typeof data === "function" ? data : completeFromList(data))(ctx);
    if (result) return result;
  }
  return null;
}

/** « Aperçu Slint »: slint-lsp's own preview window of the file (`slint/showPreview`, last exported component). */
export async function showSlintPreview(view: EditorView): Promise<void> {
  const plugin = LSPPlugin.get(view);
  if (!plugin) return;
  try {
    await plugin.client.request("workspace/executeCommand", { command: "slint/showPreview", arguments: [plugin.uri, ""] });
  } catch (e) {
    plugin.reportError(tr("extensions.cannot_preview_slint"), e);
  }
}

interface TextEdit { range: { start: { line: number; character: number }; end: { line: number; character: number } }; newText: string }

/** « Formater à l'enregistrement »: the document formatted (by its server, or the project's Prettier) before it is
 * saved. Resolves once done; a failure is reported and the text is saved as it is. */
export async function formatBeforeSave(view: EditorView): Promise<void> {
  const plugin = LSPPlugin.get(view);
  if (!plugin?.client.serverCapabilities?.documentFormattingProvider) return;
  plugin.client.sync();
  const doc = view.state.doc;
  const options = { tabSize: getIndentUnit(view.state), insertSpaces: view.state.facet(indentUnit).indexOf("\t") < 0 };
  try {
    const edits = await plugin.client.request<unknown, TextEdit[] | null>("textDocument/formatting", { textDocument: { uri: plugin.uri }, options });
    if (!edits?.length || view.state.doc !== doc) return; // typed meanwhile: saved as typed
    const changes = edits.map((e) => ({ from: plugin.fromPosition(e.range.start, doc), to: plugin.fromPosition(e.range.end, doc), insert: e.newText }));
    view.dispatch({ changes, userEvent: "format" });
  } catch (e) {
    plugin.reportError("Formatting request failed", e);
  }
}

export function lspExtensions(client: LSPClient, uri: string, servers: string[], dialogs: DialogsValue, report: (r: LspReport) => void, snippets: CompletionSource): Extension {
  return [
    client.plugin(uri),
    lspDialogs.of(dialogs),
    lspReport.of(report),
    codeActions(servers),
    inlayHints,
    // No 100 ms typing pause: the server's list is filtered locally while typing (`validFor` from lsp-client).
    autocompletion({ override: [completion, snippets], activateOnTypingDelay: 0 }),
    hoverTooltips(),
    signatureHelp({ keymap: false }),
    referencesPanel,
    // Before the default keymaps (Ctrl+Space, Escape…).
    editorShortcuts({ ...lspCommands, quickFix: undefined }),
    Prec.high(keymap.of([{ key: "Escape", run: closeReferences }])),
  ];
}
