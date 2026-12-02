/** Serializes async sends: one in flight at a time, data that arrives meanwhile is batched,
 * so terminal input reaches the PTY in typing order (each Tauri invoke is its own async task). */
export function serialWriter(send: (data: string) => Promise<unknown>): (data: string) => void {
  let pending = "";
  let busy = false;
  const flush = async () => {
    busy = true;
    while (pending) {
      const data = pending;
      pending = "";
      try { await send(data); } catch (e) { console.error("terminal write failed", e); }
    }
    busy = false;
  };
  return (data) => {
    pending += data;
    if (!busy) void flush();
  };
}
