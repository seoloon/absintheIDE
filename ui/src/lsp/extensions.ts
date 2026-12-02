import { Prec, type Extension } from "@codemirror/state";
import { keymap, type Command } from "@codemirror/view";
import { startCompletion } from "@codemirror/autocomplete";
import { formatDocument, hoverTooltips, jumpToDefinition, serverCompletion, showSignatureHelp, signatureHelp, type LSPClient } from "@codemirror/lsp-client";
import type { DialogsValue } from "@coresys/cscl-ui";
import { closeReferences, findReferences, referencesPanel } from "./references";
import { lspDialogs, renameSymbol } from "./rename";
import { codeActions, quickFix } from "./codeActions";
import { inlayHints } from "./inlayHints";
import { cmKey } from "../workbench/keymap";
import { lspReport, type LspReport } from "./clients";

export type LspCommandId = "completion" | "signature" | "definition" | "references" | "format" | "rename" | "quickFix";

/** Editor commands bound to `BINDINGS` (keys) and to the menus. */
export const lspCommands: Record<LspCommandId, Command> = {
  completion: startCompletion,
  signature: showSignatureHelp,
  definition: jumpToDefinition,
  references: findReferences,
  format: formatDocument,
  rename: renameSymbol,
  quickFix,
};

/** What an editor gets from its language server `server` (`id@root`): completion, hover, signature,
 * navigation, formatting, rename, code actions, inlay hints. `dialogs`: where rename asks the user;
 * `report`: where failures are shown. */
export function lspExtensions(client: LSPClient, uri: string, server: string, dialogs: DialogsValue, report: (r: LspReport) => void): Extension {
  return [
    client.plugin(uri),
    lspDialogs.of(dialogs),
    lspReport.of(report),
    codeActions(server),
    inlayHints,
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
