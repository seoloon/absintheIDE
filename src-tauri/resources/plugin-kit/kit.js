// Served to every plugin panel: the only way a panel talks to the IDE. See the plugin guide.
(() => {
  const pending = new Map();
  const listeners = new Set();
  let next = 0;
  const send = (type, body) => parent.postMessage({ absinthe: 1, type, ...body }, "*");
  const ask = (type, body) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    send(type, { id, ...body });
  });
  addEventListener("message", (e) => {
    if (e.source !== parent || e.data?.absinthe !== 1) return;
    const { type, id, value } = e.data;
    if (type === "reply") {
      pending.get(id)?.(value);
      pending.delete(id);
    } else if (type === "message") {
      for (const l of listeners) l(value);
    } else if (type === "theme") {
      for (const [name, color] of Object.entries(value)) document.documentElement.style.setProperty(name, color);
    }
  });
  // Moving around the IDE (palette, tabs, files) keeps working while the panel has the focus; the IDE ignores the rest.
  addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey || /^F\d+$/.test(e.key))) return;
    send("key", { value: { key: e.key, code: e.code, ctrlKey: e.ctrlKey, metaKey: e.metaKey, shiftKey: e.shiftKey, altKey: e.altKey } });
  });
  window.absinthe = {
    /** To the plugin's WebAssembly (`on-panel-message`); resolves with its answer. */
    post: (message) => ask("post", { value: String(message) }),
    onMessage: (listener) => (listeners.add(listener), () => listeners.delete(listener)),
    /** The IDE's context menu; resolves with the chosen index, or null. */
    contextMenu: (items, event) => (event?.preventDefault(), ask("menu", { value: { items, x: event?.clientX ?? 0, y: event?.clientY ?? 0 } })),
    state: { get: () => ask("state-get", {}), set: (value) => send("state-set", { value: String(value) }) },
  };
  send("ready", {});
})();
