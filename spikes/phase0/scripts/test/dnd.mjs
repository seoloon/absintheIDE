// Simulates a cross-window tab drag at browser level: intercept the drag in <src>, replay it into <dst>.
// Usage: node dnd.mjs <srcLabel> <tabText> <dstLabel> <dropX> <dropY>
const [, , src, tabText, dst, dx, dy] = process.argv;
const targets = await (await fetch("http://127.0.0.1:9222/json")).json();
const find = (l) => targets.find((t) => t.type === "page" && t.title === `Absinthe Spike — ${l}`);
async function connect(t) {
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r));
  let id = 0; const pending = new Map(); const events = [];
  ws.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id) { pending.get(m.id)?.(m); pending.delete(m.id); } else events.push(m); });
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  return { ws, send, events };
}
const S = await connect(find(src)), D = await connect(find(dst));
const ev = async (c, expr) => (await c.send("Runtime.evaluate", { expression: expr, returnByValue: true })).result?.result?.value;
const [tx, ty] = await ev(S, `__spike.tabCenter(${JSON.stringify(tabText)})`);
await S.send("Input.setInterceptDrags", { enabled: true });
await S.send("Input.dispatchMouseEvent", { type: "mousePressed", x: tx, y: ty, button: "left", clickCount: 1 });
for (let i = 1; i <= 10; i++) await S.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: tx + i * 8, y: ty + i * 20, button: "left", buttons: 1 });
await new Promise((r) => setTimeout(r, 300));
const intercepted = S.events.find((m) => m.method === "Input.dragIntercepted");
if (!intercepted) { console.log("no drag intercepted"); process.exit(1); }
const data = intercepted.params.data;
console.log("drag items:", data.items.map((i) => i.mimeType).join(", "));
for (const type of ["dragEnter", "dragOver"]) await D.send("Input.dispatchDragEvent", { type, x: +dx, y: +dy, data });
await new Promise((r) => setTimeout(r, 300));
const shot = await D.send("Page.captureScreenshot", { format: "png" });
(await import("node:fs")).writeFileSync(process.env.SHOT ?? "overlay.png", Buffer.from(shot.result.data, "base64"));
await D.send("Input.dispatchDragEvent", { type: "drop", x: +dx, y: +dy, data });
// Source side: the OS would deliver dragend to the source page; CDP ends it with a mouse release.
await S.send("Input.dispatchDragEvent", { type: "dragCancel", x: tx, y: ty, data }).catch(() => {});
await S.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: tx, y: ty, button: "left", clickCount: 1 });
await new Promise((r) => setTimeout(r, 800));
console.log("src tabs:", await ev(S, "JSON.stringify(__spike.tabs())"));
console.log("dst tabs:", await ev(D, "JSON.stringify(__spike.tabs())"));
S.ws.close(); D.ws.close();
