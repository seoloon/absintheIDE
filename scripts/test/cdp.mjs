// Usage: node cdp.mjs <targetTitleSubstring|label> <cmd> [args]
//   eval "<js>"            evaluate (awaits promises), prints JSON result
//   shot <out.png>         Page.captureScreenshot
//   click <x> <y>          left click at CSS px
//   rclick <x> <y>         right click
//   type "<text>"          insertText-free key events (one keyDown/char/keyUp per char)
//   list                   list targets
const [, , who, cmd, ...args] = process.argv;
const targets = await (await fetch("http://127.0.0.1:9222/json")).json();
if (cmd === "list" || who === "list") { console.log(targets.filter(t => t.type === "page").map(t => `${t.title} | ${t.url}`).join("\n")); process.exit(0); }
const t = targets.find(t => t.type === "page" && (t.title === who || t.title.endsWith(`— ${who}`) || false));
if (!t) { console.error("no target", who, targets.map(t => t.title)); process.exit(1); }
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise(r => ws.addEventListener("open", r));
let id = 0; const pending = new Map();
ws.addEventListener("message", e => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise(r => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const mouse = async (x, y, button) => {
  for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: +x, y: +y, button, clickCount: 1 });
};
if (cmd === "eval") {
  const expr = args[0].startsWith("@") ? (await import("node:fs")).readFileSync(args[0].slice(1), "utf8") : args[0];
  const r = await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
  console.log(JSON.stringify(r.result?.result?.value ?? r.result?.exceptionDetails?.exception?.description ?? r.result));
} else if (cmd === "shot") {
  const r = await send("Page.captureScreenshot", { format: "png" });
  (await import("node:fs")).writeFileSync(args[0], Buffer.from(r.result.data, "base64")); console.log("saved", args[0]);
} else if (cmd === "click") { await mouse(args[0], args[1], "left"); console.log("clicked");
} else if (cmd === "rclick") { await mouse(args[0], args[1], "right"); console.log("rclicked");
} else if (cmd === "type") {
  for (const ch of args[0]) {
    await send("Input.dispatchKeyEvent", { type: "keyDown", text: ch, key: ch, unmodifiedText: ch });
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: ch });
  }
  console.log("typed", args[0].length);
} else if (cmd === "enter") {
  await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: String.fromCharCode(13) });
  await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
  console.log("enter");
}
ws.close();
// key <Key> <windowsVirtualKeyCode> [modifiers: 2=Ctrl 8=Shift]
if (cmd === "key") {
  const ws2 = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => ws2.addEventListener("open", r));
  let n = 0; const s2 = (method, params) => new Promise((r) => { const i = ++n; ws2.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id === i) r(m); }); ws2.send(JSON.stringify({ id: i, method, params })); });
  const base = { key: args[0], code: args[0], windowsVirtualKeyCode: +args[1], modifiers: +(args[2] ?? 0) };
  await s2("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
  await s2("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  ws2.close(); console.log("key", args[0]);
}
// shotat <out.png> [w=1440] [h=900]: render at the mockups' size (device scale 2) without resizing the window.
if (cmd === "shotat") {
  const ws3 = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => ws3.addEventListener("open", r));
  let k = 0; const s3 = (method, params = {}) => new Promise((r) => { const i = ++k; ws3.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id === i) r(m); }); ws3.send(JSON.stringify({ id: i, method, params })); });
  const w = +(args[1] ?? 1440), h = +(args[2] ?? 900);
  await s3("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 2, mobile: false });
  await new Promise((r) => setTimeout(r, 800));
  const r = await s3("Page.captureScreenshot", { format: "png" });
  (await import("node:fs")).writeFileSync(args[0], Buffer.from(r.result.data, "base64"));
  await s3("Emulation.clearDeviceMetricsOverride");
  ws3.close(); console.log("saved", args[0]);
}
// evalat <w> <h> <@file|js>: evaluate under an emulated viewport (to test resize behaviour).
if (cmd === "evalat") {
  const ws4 = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => ws4.addEventListener("open", r));
  let k = 0; const s4 = (method, params = {}) => new Promise((r) => { const i = ++k; ws4.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id === i) r(m); }); ws4.send(JSON.stringify({ id: i, method, params })); });
  await s4("Emulation.setDeviceMetricsOverride", { width: +args[0], height: +args[1], deviceScaleFactor: 1, mobile: false });
  await new Promise((r) => setTimeout(r, 600));
  const expr = args[2].startsWith("@") ? (await import("node:fs")).readFileSync(args[2].slice(1), "utf8") : args[2];
  const r = await s4("Runtime.evaluate", { expression: expr, returnByValue: true });
  console.log(JSON.stringify(r.result?.result?.value));
  await s4("Emulation.clearDeviceMetricsOverride"); ws4.close();
}
