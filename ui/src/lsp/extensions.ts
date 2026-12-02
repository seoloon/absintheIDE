import { Prec, type Extension } from "@codemirror/state";
import { keymap, type Command } from "@codemirror/view";
import { startCompletion } from "@codemirror/autocomplete";
import { formatDocument, hoverTooltips, jumpToDefinition, serverCompletion, showSignatureHelp, signatureHelp, type LSPClient } from "@codemirror/lsp-client";
import { closeReferences, findReferences, referencesPanel } from "./references";
import { cmKey } from "../workbench/keymap";

export type LspCommandId = "completion" | "signature" | "definition" | "references" | "format";

/** Editor commands bound to `BINDINGS` (keys) and to the menus. */
export const lspCommands: Record<LspCommandId, Command> = {
  completion: startCompletion,
  signature: showSignatureHelp,
  definition: jumpToDefinition,
  references: findReferences,
  format: formatDocument,
};

/** What an editor gets from its language server: completion, hover, signature, navigation, formatting. */
export function lspExtensions(client: LSPClient, uri: string): Extension {
  return [
    client.plugin(uri),
    serverCompletion(),
    hoverTooltips(),
    signatureHelp({ keymap: false }),
    referencesPanel,
    // Before the default keymaps (Ctrl+Space, Escape…).
    Prec.high(keymap.of([
      ...(Object.keys(lspCommands) as LspCommandId[]).map((id) => ({ key: cmKey(id), run: lspCommands[id], preventDefault: true })),
      { key: "Escape", run: closeReferences },
    ])),
  ];
}
