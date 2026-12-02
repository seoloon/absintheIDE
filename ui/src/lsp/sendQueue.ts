/** Sends a window's LSP messages to the core one at a time, in order. A request first waits until every
 * local edit of the window has reached the core (`flushAll`): the core sends its `didChange` before the
 * request, so the server never answers about older text (ADR 0007). */
export function sendQueue(send: (message: string) => Promise<unknown>, flushAll: () => Promise<void>): (message: string) => void {
  const queue: string[] = [];
  let busy = false;
  const run = async () => {
    busy = true;
    while (queue.length) {
      const message = queue.shift()!;
      try {
        if (isRequest(message)) await flushAll();
        await send(message);
      } catch (e) {
        console.error("lsp send failed", e);
      }
    }
    busy = false;
  };
  return (message) => {
    queue.push(message);
    if (!busy) void run();
  };
}

function isRequest(message: string): boolean {
  const m = JSON.parse(message) as { id?: unknown; method?: unknown };
  return m.id !== undefined && typeof m.method === "string";
}
