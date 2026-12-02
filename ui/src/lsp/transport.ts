import type { Transport } from "@codemirror/lsp-client";
import { core, onCore } from "../lib/core";
import { flushAll } from "../editor/collab";
import { sendQueue } from "./sendQueue";

/** `@codemirror/lsp-client` transport to the core's multiplexed server `server` (ADR 0007):
 * `lsp_send` out, `lspMessage` core events in. */
export function coreTransport(windowLabel: string, server: string): Transport {
  const handlers = new Set<(message: string) => void>();
  // Nothing is sent before we listen: the answer to `initialize` must not arrive unheard.
  const listening = onCore(windowLabel, (e) => {
    if (e.type !== "lspMessage" || e.server !== server) return;
    const text = JSON.stringify(e.message);
    for (const h of handlers) h(text);
  });
  const send = sendQueue((message) => listening.then(() => core.lspSend(windowLabel, server, message)), flushAll);
  return { send, subscribe: (h) => void handlers.add(h), unsubscribe: (h) => void handlers.delete(h) };
}
