/** Serializes async sends: one in flight at a time, data that arrives meanwhile is batched,
 * so terminal input reaches the PTY in typing order (each Tauri invoke is its own async task).
 * `accept`: an accepted suggestion, sent alone (the core types it only while the shell waits for input), in its place
 * among the keys. */
export function serialWriter(send: (data: string, accept: boolean) => Promise<unknown>): (data: string, accept?: boolean) => void {
  const queue: { data: string; accept: boolean }[] = [];
  let busy = false;
  const flush = async () => {
    busy = true;
    while (queue.length) {
      const head = queue.shift()!;
      let data = head.data;
      while (!head.accept && queue.length && !queue[0].accept) data += queue.shift()!.data;
      try { await send(data, head.accept); } catch (e) { console.error("terminal write failed", e); }
    }
    busy = false;
  };
  return (data, accept = false) => {
    queue.push({ data, accept });
    if (!busy) void flush();
  };
}
