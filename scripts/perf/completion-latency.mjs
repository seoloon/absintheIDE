// Completion latency (keystroke → list painted) in the visible editor of a window, over CDP.
// Needs the instance started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222.
// usage: node scripts/perf/completion-latency.mjs <window label> <needle: line after which a new line is inserted> <prefix> <trigger char> <n>
// Inserts "\n<indent><prefix>" after the line holding the needle, then n times: type <trigger>, wait for the list,
// Escape, Backspace. Probe in the page: keydown (capture) → MutationObserver sees .cm-tooltip-autocomplete with
// options → double requestAnimationFrame (same end point as the typing probe of phase 1).
const [, , who, needle, prefix, trig, nArg] = process.argv;
const n = Number(nArg);
const targets = await (await fetch("http://127.0.0.1:9222/json")).json();
const t = targets.find((t) => t.type === "page" && (t.title === who || t.title.endsWith(`— ${who}`)));
if (!t) { console.error("no target", targets.map((t) => t.title)); process.exit(1); }
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
let id = 0; const pending = new Map();
ws.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const evaluate = async (expr) => (await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const key = async (k, code, vk, text) => {
  await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", key: k, code, windowsVirtualKeyCode: vk, ...(text ? { text, unmodifiedText: text } : {}) });
  await send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: vk });
};

const setup = await evaluate(`(() => {
  const c = [...document.querySelectorAll(".cm-content")].find((c) => c.offsetParent);
  const v = c.cmTile.view;
  const text = v.state.doc.toString();
  const i = text.indexOf(${JSON.stringify(needle)});
  if (i < 0) return "needle not found";
  const line = v.state.doc.lineAt(i);
  const indent = /^\\s*/.exec(line.text)[0];
  const ins = "\\n" + indent + ${JSON.stringify(prefix)};
  v.focus();
  v.dispatch({ changes: { from: line.to, insert: ins }, selection: { anchor: line.to + ins.length } });
  const p = (window.__cl = { t0: null, samples: [], misses: 0 });
  document.addEventListener("keydown", (e) => { if (e.key === ${JSON.stringify(trig)}) p.t0 = e.timeStamp; }, true);
  new MutationObserver(() => {
    if (p.t0 === null || !document.querySelector(".cm-tooltip-autocomplete li")) return;
    const t0 = p.t0; p.t0 = null;
    requestAnimationFrame(() => requestAnimationFrame(() => p.samples.push(performance.now() - t0)));
  }).observe(document.body, { childList: true, subtree: true });
  return "ok";
})()`);
if (setup !== "ok") { console.error(setup); process.exit(1); }
await sleep(1500);
let misses = 0;
for (let k = 0; k < n; k++) {
  const before = await evaluate("window.__cl.samples.length");
  await key(trig, trig === "." ? "Period" : "", trig === "." ? 190 : 0, trig);
  const end = Date.now() + 5000;
  while ((await evaluate("window.__cl.samples.length")) === before && Date.now() < end) await sleep(20);
  if ((await evaluate("window.__cl.samples.length")) === before) { misses++; await evaluate("window.__cl.t0 = null"); }
  await key("Escape", "Escape", 27);
  await key("Backspace", "Backspace", 8);
  await sleep(400);
}
const s = await evaluate("window.__cl.samples");
const warm = s.slice(1).sort((a, b) => a - b);
const q = (p) => warm[Math.min(warm.length - 1, Math.ceil(p * warm.length) - 1)];
const items = await evaluate("document.querySelectorAll('.cm-tooltip-autocomplete li').length");
console.log(JSON.stringify({ who, prefix, trig, n: s.length, misses, first: s[0]?.toFixed(1), p50: q(0.5)?.toFixed(1), p95: q(0.95)?.toFixed(1), max: warm.at(-1)?.toFixed(1), items }));
ws.close();
